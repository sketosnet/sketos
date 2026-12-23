use super::*;
use std::collections::BTreeMap;
pub(super) const SCHEMA:&str="
CREATE TABLE IF NOT EXISTS photo_places(id TEXT PRIMARY KEY,name TEXT NOT NULL,lat REAL NOT NULL,lon REAL NOT NULL,radius REAL NOT NULL);
CREATE TABLE IF NOT EXISTS photo_cameras(digest TEXT PRIMARY KEY,model TEXT NOT NULL,serial TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS photo_coordinates(digest TEXT PRIMARY KEY,lat REAL,lon REAL);";
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Index {
    pub point: Point,
    pub model: String,
    pub serial: String,
    pub tags: Value,
}
pub(super) fn index(db: &Connection, hash: &str, data: &Index) -> Result<()> {
    let write = |db: &Connection| -> Result<()> {
        record(db, hash, data.point)?;
        crate::workspace::write_queue::execute(db,
            "INSERT OR REPLACE INTO photo_cameras VALUES(?,?,?)",
            params![hash, data.model, data.serial],
        )?;
        if data.tags.is_object() {
            crate::workspace::write_queue::execute(db,"INSERT OR IGNORE INTO photo_exif_cache VALUES(?,?)",params![hash,data.tags.to_string()])?;
        }
        Ok(())
    };
    if db.is_autocommit() {
        let tx = crate::workspace::write_queue::transaction(db)?;
        write(&tx)?;
        tx.commit()?;
    } else {
        write(db)?;
    }
    Ok(())
}
pub(super) fn label_page(db: &Connection, items: &mut [Value]) -> Result<()> {
    let places = definitions(db)?;
    if places.is_empty() {
        return Ok(());
    }
    let mut q=db.prepare("SELECT lat,lon FROM photo_coordinates c JOIN photo_shared p ON p.digest=c.digest WHERE p.id=? AND lat IS NOT NULL")?;
    for item in items {
        if let Some(point) = q
            .query_row([item["id"].as_str().unwrap_or("")], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?
            && let Some(p) = nearest(&places, point)
        {
            item["place"] = json!(p.name);
        }
    }
    Ok(())
}
pub(super) type Point = Option<(f64, f64)>;
fn point(a: f64, b: f64) -> Point {
    (a.abs() <= 90. && b.abs() <= 180.).then_some((a, b))
}
pub(super) fn coordinates(tags: &Value) -> Point {
    let data = tags.as_object()?;
    let get = |name: &str| {
        data.get(&format!("Composite:{name}")).or_else(|| {
            data.iter()
                .find(|(key, _)| key.rsplit(':').next() == Some(name))
                .map(|(_, v)| v)
        })
    };
    if let (Some(a), Some(b)) = (
        get("GPSLatitude").and_then(Value::as_f64),
        get("GPSLongitude").and_then(Value::as_f64),
    ) {
        let sign = |name: &str, negative: &str, n: f64| {
            if get(name).and_then(Value::as_str) == Some(negative) {
                -n.abs()
            } else {
                n
            }
        };
        return point(
            sign("GPSLatitudeRef", "S", a),
            sign("GPSLongitudeRef", "W", b),
        );
    }
    let raw = get("GPSCoordinates")?
        .as_str()?
        .trim()
        .trim_end_matches('/');
    let mut values = raw.split_whitespace();
    if let (Some(a), Some(b)) = (values.next(), values.next()) {
        return point(a.parse().ok()?, b.parse().ok()?);
    }
    if !raw.starts_with(['+', '-']) {
        return None;
    }
    let split = 1 + raw[1..].find(['+', '-'])?;
    let (a, rest) = raw.split_at(split);
    let b = &rest[..rest[1..].find(['+', '-']).map_or(rest.len(), |n| n + 1)];
    if a.split('.').next()?.len() != 3 || b.split('.').next()?.len() != 4 {
        return None;
    }
    point(a.parse().ok()?, b.parse().ok()?)
}
pub(super) fn record(db: &Connection, hash: &str, location: Point) -> Result<()> {
    let (lat, lon) = location.unzip();
    crate::workspace::write_queue::execute(&db,
        "INSERT INTO photo_coordinates VALUES(?,?,?) ON CONFLICT(digest) DO UPDATE SET lat=excluded.lat,lon=excluded.lon WHERE lat IS NULL AND excluded.lat IS NOT NULL",
        params![hash, lat, lon],
    )?;
    Ok(())
}
#[derive(serde::Serialize)]
struct Place {
    id: String,
    name: String,
    latitude: f64,
    longitude: f64,
    radius: f64,
}
fn definitions(db: &Connection) -> Result<Vec<Place>> {
    let mut q = db.prepare("SELECT id,name,lat,lon,radius FROM photo_places ORDER BY name,id")?;
    Ok(q.query_map([], |r| {
        Ok(Place {
            id: r.get(0)?,
            name: r.get(1)?,
            latitude: r.get(2)?,
            longitude: r.get(3)?,
            radius: r.get(4)?,
        })
    })?
    .collect::<rusqlite::Result<_>>()?)
}
fn nearest(places: &[Place], (lat, lon): (f64, f64)) -> Option<&Place> {
    places
        .iter()
        .filter_map(|p| {
            let a = ((lat - p.latitude).to_radians() / 2.).sin().powi(2)
                + lat.to_radians().cos()
                    * p.latitude.to_radians().cos()
                    * ((lon - p.longitude).to_radians() / 2.).sin().powi(2);
            let meters = 12742017.6 * a.clamp(0., 1.).sqrt().asin();
            (meters <= p.radius).then_some((meters, p))
        })
        .min_by(|(a, p), (b, q)| {
            a.total_cmp(b)
                .then(p.radius.total_cmp(&q.radius))
                .then(p.id.cmp(&q.id))
        })
        .map(|(_, p)| p)
}
// Derive matches only from the caller's current wall, including Space grants.
fn visit(
    db: &Connection,
    places: &[Place],
    mut callback: impl FnMut(&str, &str, &Place) -> Result<()>,
) -> Result<()> {
    if places.is_empty() {
        return Ok(());
    }
    let mut q=db.prepare("SELECT w.id,w.kind,c.lat,c.lon FROM visible_wall w JOIN photo_coordinates c ON c.digest=w.digest WHERE c.lat IS NOT NULL ORDER BY w.captured DESC,w.id DESC")?;
    let mut rows = q.query([])?;
    while let Some(row) = rows.next()? {
        if let Some(p) = nearest(places, (row.get(2)?, row.get(3)?)) {
            callback(row.get_ref(0)?.as_str()?, row.get_ref(1)?.as_str()?, p)?;
        }
    }
    Ok(())
}
pub(super) fn filter(db: &Connection, name: &str) -> Result<()> {
    let places = definitions(db)?;
    db.execute_batch("CREATE TEMP TABLE place_matches(id TEXT PRIMARY KEY)")?;
    let mut insert = db.prepare("INSERT INTO place_matches VALUES(?)")?;
    visit(db, &places, |id, _, p| {
        if p.name == name {
            insert.execute([id])?;
        }
        Ok(())
    })
}
impl Catalog {
    pub fn save_place(
        &self,
        actor: &Actor,
        id: &str,
        name: &str,
        lat: f64,
        lon: f64,
        radius: f64,
    ) -> Result<Value> {
        let name = name.trim();
        ensure!(
            actor.admin
                && !name.is_empty()
                && name.chars().count() <= 120
                && !name.chars().any(char::is_control)
                && point(lat, lon).is_some()
                && (1.0..=100000.).contains(&radius),
            "invalid place"
        );
        let db = self.0.db()?;
        let place_id = if id.is_empty() { core::token()? } else { id.to_owned() };
        if id.is_empty() {
            crate::workspace::write_queue::execute(&db,
                "INSERT INTO photo_places VALUES(?,?,?,?,?)",
                params![&place_id, name, lat, lon, radius],
            )?;
        } else {
            ensure!(
                crate::workspace::write_queue::execute(&db,
                    "UPDATE photo_places SET name=?,lat=?,lon=?,radius=? WHERE id=?",
                    params![name, lat, lon, radius, id]
                )? == 1,
                "missing place"
            );
        }
        Ok(json!({"id":place_id,"name":name,"latitude":lat,"longitude":lon,"radius":radius}))
    }
    pub fn delete_place(&self, actor: &Actor, id: &str) -> Result<Value> {
        ensure!(actor.admin, "admin only");
        ensure!(
            crate::workspace::write_queue::execute(&self.0.db()?,
                "DELETE FROM photo_places WHERE id=?", [id])?
                == 1,
            "missing place"
        );
        Ok(json!({}))
    }
    pub fn place_libraries(&self, actor: &Actor, space: &str) -> Result<Value> {
        let db = self.visible_db(space)?;
        let places = definitions(&db)?;
        let mut groups = BTreeMap::<String, Value>::new();
        let empty = |p: &Place| json!({"name":p.name,"photos":0,"videos":0,"locations":[]});
        if actor.admin {
            for p in &places {
                let g = groups.entry(p.name.clone()).or_insert_with(|| empty(p));
                g["locations"].as_array_mut().unwrap().push(json!(p));
            }
        }
        visit(&db, &places, |id, kind, p| {
            let g = groups.entry(p.name.clone()).or_insert_with(|| empty(p));
            let key = if kind == "photo" { "photos" } else { "videos" };
            g[key] = json!(g[key].as_u64().unwrap() + 1);
            if g["cover"].is_null() {
                g["cover"] = json!(id);
            }
            Ok(())
        })?;
        let pending:i64=db.query_row("SELECT count(*) FROM visible_wall w WHERE NOT EXISTS(SELECT 1 FROM photo_coordinates c WHERE c.digest=w.digest)",[],|r|r.get(0))?;
        Ok(json!({"items":groups.into_values().collect::<Vec<_>>(),"pending":pending}))
    }
    pub(super) fn location_info(&self, hash: &str, tags: &Value) -> Result<Value> {
        let db = self.0.db()?;
        record(&db, hash, coordinates(tags))?;
        location_value(&db,hash,tags)
    }
}
pub(super) fn location_value(db:&Connection,hash:&str,tags:&Value)->Result<Value> {
    let point = match coordinates(tags) {
        Some(point)=>Some(point),
        None=>db.query_row("SELECT lat,lon FROM photo_coordinates WHERE digest=? AND lat IS NOT NULL AND lon IS NOT NULL",[hash],|r|Ok((r.get::<_,f64>(0)?,r.get::<_,f64>(1)?))).optional()?,
    };
    let Some((lat,lon))=point else{return Ok(Value::Null);};
    let places=definitions(db)?;
    let place=nearest(&places,(lat,lon));
    Ok(json!({"latitude":lat,"longitude":lon,"name":place.map(|p|&p.name),"place":place}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gps_and_nearest() {
        assert_eq!(
            coordinates(&json!({"Keys:GPSCoordinates":"+40.2-073.5+008.1/"})),
            Some((40.2, -73.5))
        );
        assert_eq!(
            coordinates(
                &json!({"GPS:GPSLatitude":40.2,"GPS:GPSLongitude":73.5,"GPS:GPSLongitudeRef":"W"})
            ),
            Some((40.2, -73.5))
        );
        assert_eq!(coordinates(&json!({"GPSCoordinates":"+91-073/"})), None);
        let p = |name: &str, lon, radius| Place {
            id: name.into(),
            name: name.into(),
            latitude: 0.,
            longitude: lon,
            radius,
        };
        let circles = [
            p("far", 0.001, 300.),
            p("near", 0., 200.),
            p("small", 0., 100.),
        ];
        assert_eq!(nearest(&circles, (0., 0.)).unwrap().name, "small");
        assert_eq!(nearest(&circles, (0., 0.001)).unwrap().name, "far");
        assert!(nearest(&circles, (1., 0.)).is_none());
    }
}
