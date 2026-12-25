"use strict";
(() => {
  const el = id => document.getElementById(id);
  const storageKey = "sketos-guest-album";
  const validKey = /^[0-9a-f]{64}$/;
  let key = location.hash.slice(1);
  // Keep the link out of requests, history and the address bar. A fresh visit
  // to /guest without a link must not open a previous guest's album.
  if (location.hash) {
    history.replaceState({guest: true}, "", location.pathname);
    try {
      sessionStorage.removeItem(storageKey);
      if (validKey.test(key)) sessionStorage.setItem(storageKey, key);
    } catch {}
  } else if (history.state?.guest) {
    try { key = sessionStorage.getItem(storageKey) || ""; } catch {}
  }
  window.addEventListener("hashchange", () => location.reload());
  window.addEventListener("pageshow", e => { if (e.persisted) location.reload(); });

  const viewer = el("viewer");
  let cleanup = () => {};
  function unavailable() {
    key = "";
    try { sessionStorage.removeItem(storageKey); } catch {}
    if (viewer.open) viewer.close();
    cleanup();
    el("upload").hidden = el("gallery").hidden = true;
    el("title").textContent = "Album unavailable";
    el("details").textContent = "This link may be incomplete, expired or turned off. Ask the organizer for a new link.";
  }
  async function request(path, body) {
    const response = await fetch("/guest-api/" + path, {
      method: "POST", headers: {"X-Sketos-Album": key}, body,
      credentials: "omit", cache: "no-store", redirect: "error"
    });
    if (response.status === 401 || response.status === 403 ||
        (response.status === 404 && !path.startsWith("preview/"))) unavailable();
    if (path === "upload" && !response.ok) throw response;
    if (!response.ok) throw response.status;
    return response;
  }

  function uploadError(error) {
    if (error instanceof Response) {
      switch (error.headers.get("x-sketos-reason")) {
        case "metadata": return "Couldn’t read the photo’s details. Choose the original in Files or send a JPEG copy.";
        case "dimensions": return "Unsupported image dimensions. Try sending a smaller JPEG copy.";
        case "preview": return "Couldn’t create a preview. Export this photo as a JPEG and send that copy.";
        case "import": return "Couldn’t save this photo. Retry, then ask the organizer for help if it still fails.";
      }
      error = error.status;
    }
    return ({
      413: "Too large to send", 415: "Unsupported format", 422: "Couldn’t read this photo",
      409: "Album busy", 429: "Too many uploads", 507: "Album full"
    })[error] || "Couldn’t confirm upload";
  }

  function uploads(remaining) {
    const choose = el("choose"), send = el("send"), files = el("files");
    const progress = el("progress"), status = el("status");
    let pending = [];
    el("upload").hidden = false;
    function update() {
      choose.disabled = !remaining;
      choose.classList.toggle("primary", !pending.length);
      choose.textContent = pending.length ? "Change selection" : "Choose photos";
      send.hidden = !pending.length || !remaining;
      send.disabled = pending.length > remaining;
      if (send.disabled || !remaining) {
        status.className = "error";
        status.textContent = remaining
          ? "This link can accept " + remaining + " more. Choose fewer photos."
          : "This link has reached its upload limit. Ask the organizer for a new link.";
      }
    }
    choose.onclick = () => files.click();
    files.onchange = () => {
      if (!files.files.length || choose.disabled) return;
      el("queue").replaceChildren();
      status.className = status.textContent = "";
      progress.hidden = true;
      pending = [];
      for (const file of files.files) {
        const row = document.createElement("li"), label = document.createElement("span");
        row.append(file.name, label);
        el("queue").append(row);
        const dng = /\.dng$/i.test(file.name) || /^image\/(x-adobe-|x-)?dng$/i.test(file.type);
        const limit = dng ? 95 : 32;
        if (file.size > limit * 1024 * 1024 || !file.size) {
          row.className = "error";
          label.textContent = file.size ? "Too large to send. Limit is " + limit + " MiB." : "Empty file";
        } else {
          label.textContent = "Ready";
          pending.push({file, row, label});
        }
      }
      files.value = "";
      const skipped = el("queue").childElementCount - pending.length;
      if (skipped) {
        status.className = "error";
        status.textContent = skipped + " skipped. Check the list below.";
      }
      send.textContent = "Send " + count(pending.length);
      update();
    };
    send.onclick = async () => {
      choose.disabled = send.disabled = true;
      progress.max = pending.length;
      progress.value = 0;
      progress.hidden = false;
      status.className = "";
      const failed = [];
      for (const item of pending) {
        const {file, row, label} = item;
        if (!key) return;
        status.textContent = "Sending " + (progress.value + 1) + " of " + pending.length + "… Keep this page open.";
        row.className = "";
        label.textContent = "Sending…";
        try {
          // Send the selected File untouched so embedded camera and GPS tags survive.
          const result = await (await request("upload", file)).json();
          if (!result.ok) throw 422;
          label.textContent = "Sent";
          remaining--;
        } catch (error) {
          if (!key) return;
          row.className = "error";
          const ref = error instanceof Response && error.headers.get("x-sketos-reference");
          label.textContent = uploadError(error) + (ref && /^[0-9A-F]{8}$/.test(ref) ? " Ref " + ref : "");
          failed.push(item);
          if ((error instanceof Response ? error.status : error) === 507) {
            remaining = 0;
            for (const rest of pending.slice(progress.value + 1)) rest.label.textContent = "Not sent";
            progress.hidden = true;
            update();
            return;
          }
        }
        progress.value++;
      }
      const sent = pending.length - failed.length;
      pending = failed;
      status.className = failed.length ? "error" : "";
      status.textContent = count(sent) + " sent. " + (failed.length
        ? failed.length + " failed. Check the list below."
        : "Thank you for sharing!");
      send.textContent = "Retry failed";
      update();
    };
    update();
  }

  function count(n) {
    return n + (n === 1 ? " photo" : " photos");
  }

  function gallery(photos) {
    document.querySelector("main").className = "gallery";
    el("gallery").hidden = false;
    const tiles = [], urls = new Map(), queue = new Set(), loading = new Set();
    let current = -1;
    // Fetch only nearby images, keeping a small number of requests in flight.
    const nearby = new Set();
    const observer = new IntersectionObserver(entries => {
      for (const item of entries) {
        const index = Number(item.target.dataset.index);
        if (item.isIntersecting) {
          nearby.add(index);
          if (!urls.has(index)) queue.add(index);
        } else {
          nearby.delete(index);
          release(index);
        }
      }
      pump();
    }, {rootMargin: "200px"});
    function release(index) {
      if (index < 0 || index === current || nearby.has(index)) return;
      queue.delete(index);
      if (urls.has(index)) URL.revokeObjectURL(urls.get(index));
      urls.delete(index);
      tiles[index].replaceChildren();
    }
    function paint(index, message) {
      const targets = [tiles[index]];
      if (current === index) targets.push(el("stage"));
      for (const target of targets) {
        if (message) target.textContent = message;
        else {
          const img = new Image();
          img.alt = "Photo " + (index + 1);
          img.src = urls.get(index);
          target.replaceChildren(img);
        }
      }
    }
    async function displayPhoto(response) {
      const blob = await response.blob();
      const turns = Number(response.headers.get("x-sketos-turns"));
      if (![1, 2, 3].includes(turns)) return blob;
      // Manual Photos rotations are separate from the original's orientation.
      const bitmap = await createImageBitmap(blob);
      try {
        const canvas = document.createElement("canvas");
        canvas.width = turns % 2 ? bitmap.height : bitmap.width;
        canvas.height = turns % 2 ? bitmap.width : bitmap.height;
        const context = canvas.getContext("2d");
        context.translate(canvas.width / 2, canvas.height / 2);
        context.rotate(turns * Math.PI / 2);
        context.drawImage(bitmap, -bitmap.width / 2, -bitmap.height / 2);
        return await new Promise(resolve => canvas.toBlob(resolve, "image/jpeg", .95));
      } finally { bitmap.close(); }
    }
    async function load(index) {
      loading.add(index);
      try {
        const response = await request("preview/" + encodeURIComponent(photos[index]));
        const blob = await displayPhoto(response);
        if (!key || (!nearby.has(index) && current !== index)) return;
        urls.set(index, URL.createObjectURL(blob));
        paint(index);
      } catch {
        if (key) paint(index, "Photo unavailable");
      } finally {
        loading.delete(index);
        pump();
      }
    }
    function pump() {
      while (key && loading.size < 3 && queue.size) {
        const index = queue.has(current) ? current : queue.values().next().value;
        queue.delete(index);
        if (!loading.has(index) && !urls.has(index)) load(index);
      }
    }
    function show(index) {
      if (index < 0 || index >= photos.length) return;
      const old = current;
      current = index;
      release(old);
      el("position").textContent = (index + 1) + " of " + photos.length;
      el("prev").disabled = index === 0;
      el("next").disabled = index === photos.length - 1;
      if (urls.has(index)) paint(index);
      else {
        el("stage").textContent = "Loading…";
        queue.add(index);
        pump();
      }
      if (!viewer.open) viewer.showModal();
    }
    photos.forEach((id, index) => {
      const tile = document.createElement("button");
      tile.dataset.index = index;
      tile.setAttribute("aria-label", "Open photo " + (index + 1));
      tile.onclick = () => show(index);
      tiles.push(tile);
      el("gallery").append(tile);
      observer.observe(tile);
    });
    el("prev").onclick = () => show(current - 1);
    el("next").onclick = () => show(current + 1);
    el("close").onclick = () => viewer.close();
    viewer.onkeydown = event => {
      if (event.key === "ArrowLeft") show(current - 1);
      if (event.key === "ArrowRight") show(current + 1);
    };
    viewer.onclose = () => {
      const old = current;
      current = -1;
      release(old);
      el("stage").replaceChildren();
    };
    cleanup = () => {
      observer.disconnect();
      for (const url of urls.values()) URL.revokeObjectURL(url);
      urls.clear();
      el("gallery").replaceChildren();
    };
  }

  async function open() {
    if (!validKey.test(key)) return unavailable();
    el("reload").hidden = true;
    try {
      const album = await (await request("info")).json();
      const expiry = new Date(album.expires * 1000);
      const caption = album.kind === "view" ? count(album.photos.length) + " · " : "";
      el("title").textContent = album.title;
      el("details").textContent = caption + "Link expires " + expiry.toLocaleString(undefined, {
        dateStyle: "medium", timeStyle: "short"
      });
      if (album.kind === "upload") uploads(album.remaining);
      else gallery(album.photos);
      function checkExpiry() {
        const delay = expiry - Date.now();
        if (delay > 0) setTimeout(checkExpiry, Math.min(delay, 2147483647));
        else unavailable();
      }
      checkExpiry();
    } catch {
      if (!key) return;
      el("details").textContent = "Couldn’t reach the album. Check your connection and try again.";
      el("reload").hidden = false;
    }
  }
  el("reload").onclick = open;
  open();
})();
