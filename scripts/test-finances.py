"""Local server, synthetic money only. Never contact a bank."""
import importlib.util
import json
from pathlib import Path
import unittest
import uuid

spec = importlib.util.spec_from_file_location("fixtures", Path(__file__).with_name("test-large-files.py"))
fixtures = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fixtures)
DAY = "2027-01-01"


class Finances(fixtures.LargeFiles):
    test_upload_resume_existing_sparse_file_and_permissions = None

    def setUp(self):
        super().setUp()
        self.api("set-app", {"app":"finances","enabled":True})
        self.key = self.api("launch", {"app":"finances"})["token"]
        self.version = 0
        self.call("read")

    def call(self, action, status=200, key=None, **args):
        payload = dict(action=action, version=self.version, request=str(uuid.uuid4()))
        payload.update(args)
        h,data = self.request("POST", "/finances-api", json.dumps(payload),
                              {"Content-Type":"application/json"}, status, key or self.key)
        if status == 200:
            self.assertEqual(h["cache-control"], "no-store")
            res = json.loads(data)
            self.book = res["book"]
            self.version = self.book["version"]
            return res["result"]

    def account(self, name, kind, amount):
        return self.call("account", name=name, date=DAY, kind=kind, amount=amount)["id"]

    def test_access(self):
        self.call("read",403,key=self.api("launch",{"app":"files"})["token"])
        self.api("items",token=self.key,status=403)
        self.account("Private canary","checking",100000)
        credentials = dict(user="reader",password="isolated reader password")
        self.api("add-user",credentials)
        reader=self.api("login",credentials)["token"]
        self.api("launch",{"app":"finances"},token=reader,status=403)
        space=self.api("space-directory",{"spaces":{"op":"create","name":"Adults"}})["id"]
        self.api("space-directory",{"spaces":{"op":"member","space":space,"user":"reader","enabled":True}})
        self.api("app-access",{"app":"finances","space":space})
        viewer=self.api("launch",{"app":"finances"},token=reader)["token"]
        self.call("read",key=viewer)
        self.assertFalse(self.book["admin"])
        self.assertEqual(self.book["accounts"][-1]["name"],"Private canary")
        for op in ["account","post","backup","sync","connect","value","restore","import","statement"]:
            self.call(op,403,key=viewer)
        self.api("app-access",{"app":"finances","space":""})
        self.call("read",401,key=viewer)
        self.assertNotIn("finances",self.api("status",token=reader)["apps"])

    def test_disable_remove_and_reenable(self):
        self.account("Cash","cash",125)
        self.api("set-app", {"app":"finances","enabled":False})
        self.call("read",401)
        self.api("remove-app", {"app":"finances"})
        self.api("launch", {"app":"finances"}, status=403)
        self.api("set-app", {"app":"finances","enabled":True})
        self.key = self.api("launch", {"app":"finances"})["token"]
        self.call("read")
        self.assertEqual(self.book["accounts"][-1]["name"],"Cash")

    def test_missing_storage_fails_closed(self):
        self.account("Wallet","wallet",1500)
        directory=self.core/"finances"
        directory.rename(self.core/"moved")
        self.call("read",400)
        self.call("account",400,name="New",kind="cash",amount=0,date=DAY)
        self.assertFalse(directory.exists())
        (self.core/"moved").rename(directory)
        (directory/"server.key").rename(directory/"lost")
        self.call("read",400)
        self.assertIn("finances",self.api("status")["apps"])

    def test_large_backup(self):
        cash=self.account("Cash","cash",0)
        # Exceed the general API's 7 MiB cap with an actual encrypted archive.
        for i in range(6):
            rows=[dict(name="example"*25+str(i),amount=n+1,date=DAY) for n in range(2000)]
            self.call("import",account=cash,rows=rows)
        args=dict(passphrase="large generated test file")
        archive=self.call("backup",**args)["archive"]
        self.assertGreater(len(archive),7*1024*1024)
        self.assertEqual(self.call("verify",archive=archive,**args)["version"],self.version)

    def test_loan_wallet_and_retirement(self):
        bank=self.account("Checking","checking",200000)
        loan=self.account("Mortgage","mortgage",10000000)
        wallet=self.account("Venmo","wallet",0)
        plan=self.account("Work plan","retirement",1000000)
        self.call("post",account=bank,date=DAY,name="House payment",kind="payment",amount=100000,
                  split=[dict(account=loan,amount=75000),dict(account="interest",amount=25000)])
        for dest in [wallet,plan]:
            self.call("post",account=bank,other=dest,date=DAY,name="Transfer",kind="transfer",amount=10000)
        self.call("value",account=plan,date="2027-01-02",amount=1015000,name="Plan statement")
        self.call("post",400,account=bank,other=plan,date=DAY,name="Earlier",kind="transfer",amount=5000)
        def balance(account):
            return sum(dict(e["lines"]).get(account,0) for e in self.book["entries"])
        self.assertEqual([balance(k) for k in [bank,loan,wallet,plan,"interest","valuation"]],
                         [80000,-9925000,10000,1015000,25000,-5000])

    def test_edited_categories_quick_post_undo_and_card_match(self):
        bank=self.account("Checking","checking",50000)
        card=self.account("Card","card",8000)
        category=self.call("account",kind="expense",name="Pet costs")["id"]
        self.call("edit",account=category,name="Pet care",group="Household")
        current=next(a for a in self.book["accounts"] if a["id"]==category)
        self.assertEqual((current["name"],current["group"]),("Pet care","Household"))
        self.assertEqual(len(self.book["entries"]),2)

        def imported(account,name,n):
            self.call("import",account=account,rows=[dict(date=DAY,name=name,amount=n)])
            return next(row["id"] for row in self.book["feed"].values() if row["name"]==name)

        source=imported(bank,"Market",-3750)
        purchase=dict(account=bank,date=DAY,name="Market",kind="expense",amount=3750,
                      split=[dict(account=category,amount=3750)])
        self.call("resolve",source=source,decision="post",transaction=purchase)
        posted=self.book["feed"][source]["entry"]
        self.assertEqual(dict(self.book["entries"][-1]["lines"]),{bank:-3750,category:3750})
        self.call("reverse",date=DAY,entry=posted,reason="Undo classification")
        self.assertEqual(self.book["feed"][source]["status"],"review")
        purchase["split"][0]["account"]="groceries"
        self.call("resolve",source=source,decision="post",transaction=purchase)

        credit=imported(card,"Payment received",2000)
        debit=imported(bank,"Online transfer",-2000)
        self.call("resolve",source=credit,decision="post",transaction=dict(
            account=bank,other=card,amount=2000,kind="transfer",date=DAY,name="Payment received"))
        payment=self.book["feed"][credit]["entry"]
        self.call("resolve",source=debit,decision="match",entry=payment)
        self.assertEqual(len(self.book["entries"]),6)
        def total(key):
            return sum(dict(e["lines"]).get(key,0) for e in self.book["entries"])
        self.assertEqual([total(k) for k in [bank,card,category,"groceries"]],[44250,-6000,0,3750])

    def test_journal(self):
        bank=self.account("Checking","checking",240000)
        card=self.account("Card","card",42000)
        tx=dict(account=card, date=DAY, name="Corner store", kind="expense",
                amount=6450,split=[dict(account="groceries",amount=4950),dict(account="household",amount=1500)])
        self.call("post",400,**{**tx,"amount":6451})
        request=str(uuid.uuid4())
        version=self.version
        purchase=self.call("post",request=request,**tx)["id"]
        self.assertTrue(self.call("post",version=version,request=request,**tx)["replayed"])
        self.call("post",409,version=version,**tx)
        self.call("post",409,request=request,**{**tx,"amount":7777})
        self.assertEqual(len(self.book["entries"]),3)
        refund=dict(kind="refund",account=card,date=DAY,amount=1000,split=[dict(account="household",amount=1000)],related=purchase,name="Refund")
        self.call("post",**refund)
        self.call("post",400,**refund)
        payment=self.call("post",kind="transfer",account=bank,other=card,amount=20000,date=DAY,name="Pay card")["id"]
        for account,n in [(card,20000),(bank,-20000)]:
            row=dict(date=DAY,name="Payment",amount=n)
            self.assertEqual(self.call("import",account=account,rows=[row])["added"],1)
            self.assertEqual(self.call("import",account=account,rows=[row])["skipped"],1)
            source=next(v["id"] for v in self.book["feed"].values() if v["account"]==account)
            self.call("resolve",source=source,decision="match",entry=payment)
        self.assertEqual(len(self.book["entries"]),5)
        self.assertTrue(all(sum(n for k,n in e["lines"])==0 for e in self.book["entries"]))
        ids=[e["id"] for e in self.book["entries"] if card in dict(e["lines"])]
        self.call("statement",400,account=card,date=DAY,ending=27451,entries=ids)
        self.call("statement",account=card,date=DAY,ending=27450,entries=ids)
        self.call("reverse",400,entry=payment,date=DAY,reason="mistake")
        self.call("reopen",account=card,reason="wrong date")
        self.call("reverse",entry=payment,date=DAY,reason="mistake")
        self.assertTrue(all(f["status"]=="review" for f in self.book["feed"].values()))

    def test_backup_and_restart(self):
        home=self.account("Canary Street","home",38000000)
        self.call("value",account=home,name="Estimate",date=DAY,amount=38500000)
        self.call("value",account=home,name="Statement",date="2027-02-01",amount=38500000)
        self.assertEqual(len(self.book["values"]),2)
        self.assertIsNone(self.book["values"][-1]["entry"])
        self.call("value",400,account=home,name="Old",date="2027-01-25",amount=39000000)
        saved=self.book["entries"]
        self.assertEqual(dict(saved[-1]["lines"])[home],500000)
        args=dict(passphrase="long temporary test phrase")
        archive=self.call("backup",**args)["archive"]
        self.assertNotIn("Canary Street",archive)
        self.call("verify",400,archive=archive,passphrase="wrong recovery password")
        self.assertEqual(self.call("verify",archive=archive,**args)["entries"],2)
        self.call("restore",400,archive=archive,**args)
        self.stop()
        self.assertNotIn(b"Canary Street",(self.core/"finances/book.sqlite").read_bytes())
        self.start()
        self.token=self.api("login",dict(user="owner",password="large file test password"))["token"]
        self.key=self.api("launch",dict(app="finances"))["token"]
        self.call("read")
        self.assertEqual(self.book["entries"],saved)
        self.stop()
        self.core=self.base/"replacement"
        self.start(True)
        self.token=self.api("claim",dict(user="owner",password="another isolated password",name="Fresh"),token=self.setup)["token"]
        self.api("set-app",dict(app="finances",enabled=True))
        self.key=self.api("launch",dict(app="finances"))["token"]
        self.call("read")
        self.call("restore",archive=archive,**args)
        self.assertEqual(self.book["entries"],saved)
        self.assertEqual(self.book["connections"],[])


if __name__ == "__main__":
    unittest.main()
