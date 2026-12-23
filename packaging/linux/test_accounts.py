"""No system changes. Check the exact boundary exposed to Sketos."""
import unittest
from types import SimpleNamespace as Row
from unittest.mock import patch
import accounts


class BrokerTest(unittest.TestCase):
    def test_directory_includes_primary_and_supplementary_members_only(self):
        family = Row(gr_name="family", gr_gid=1200, gr_mem=["jane", "root"])
        people = [Row(pw_name=name, pw_uid=uid, pw_gid=gid) for name,uid,gid in
                  [("jane",1001,1001),("dick",1002,1200),("root",0,0),("guest",1100,1100)]]
        with patch.object(accounts.grp,"getgrnam",return_value=family), \
             patch.object(accounts.grp,"getgrall",return_value=[family]), \
             patch.object(accounts.pwd,"getpwall",return_value=people):
            self.assertEqual(accounts.directory(),{"users":{"jane":1001,"dick":1002},
                                                   "groups":{"Family":["dick","jane"]}})

    @patch.object(accounts.subprocess,"run")
    @patch.object(accounts,"directory",return_value={"users":{"jane":1001}})
    def test_cannot_change_an_existing_account(self, directory, run):
        with patch.object(accounts.pwd,"getpwnam",return_value=object()):
            for user in ["root","jane","--admin"]:
                with self.assertRaises(ValueError):
                    accounts.handle(dict(op="create",user=user,password="test-only-value"))
        run.assert_not_called()

    @patch.object(accounts.subprocess,"run")
    def test_creation_uses_no_shell_or_password_arguments(self, run):
        with patch.object(accounts.pwd,"getpwnam",side_effect=KeyError), \
             patch.object(accounts.grp,"getgrall",return_value=[]):
            accounts.create("jane","test-only-value")
        first, second = run.call_args_list
        self.assertIn("/usr/sbin/nologin",first.args[0])
        self.assertIn("family",first.args[0])
        self.assertEqual(second.args[0],["/usr/sbin/chpasswd"])
        self.assertEqual(second.kwargs["input"],b"jane:test-only-value\n")
