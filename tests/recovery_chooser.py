"""One private XDG session's file chooser for the Linux Desktop recovery drill."""

from pathlib import Path
import sys

import dbus
from dbus.mainloop.glib import DBusGMainLoop
import dbus.service
from gi.repository import GLib

CHOOSER = "org.freedesktop.portal.FileChooser"
ROOT = "/org/freedesktop/portal/desktop"


class Chooser(dbus.service.Object):
    @dbus.service.method(dbus.PROPERTIES_IFACE, in_signature="s", out_signature="a{sv}")
    def GetAll(self, interface):
        return {"version": dbus.UInt32(3)} if interface == CHOOSER else {}

    @dbus.service.method(dbus.PROPERTIES_IFACE, in_signature="ss", out_signature="v")
    def Get(self, interface, name):
        return self.GetAll(interface)[name]

    def select(self, sender, options, action):
        request = ROOT + "/request/" + sender[1:].replace(".", "_") + "/" + options["handle_token"]

        def reply():
            method, path = selection.read_text().splitlines()
            if method != action:
                raise ValueError("Unexpected file chooser operation")
            signal = dbus.lowlevel.SignalMessage(request, "org.freedesktop.portal.Request", "Response")
            signal.append(0, {"uris": [Path(path).as_uri()]}, signature="ua{sv}")
            self.connection.send_message(signal)
            selection.unlink()
            return False

        GLib.idle_add(reply)
        return request

    @dbus.service.method(CHOOSER, in_signature="ssa{sv}", out_signature="o", sender_keyword="sender")
    def OpenFile(self, parent, title, options, sender=None):
        if not options.get("directory"):
            raise ValueError("Expected folder selection")
        return self.select(sender, options, "open")

    @dbus.service.method(CHOOSER, in_signature="ssa{sv}", out_signature="o", sender_keyword="sender")
    def SaveFile(self, parent, title, options, sender=None):
        return self.select(sender, options, "save")


if __name__ == "__main__":
    DBusGMainLoop(set_as_default=True)
    selection = Path(sys.argv[1])
    bus = dbus.service.BusName("org.freedesktop.portal.Desktop", dbus.SessionBus(), do_not_queue=True)
    chooser = Chooser(bus, ROOT)
    print("ready", flush=True)
    GLib.MainLoop().run()
