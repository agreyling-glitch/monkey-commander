"""Embedded single-share GVfs adapter. Only the Rust worker sees its stdout."""
import json
import os
import sys
from urllib.parse import quote

try:
    from gi.repository import Gio, GLib
except ImportError:
    sys.exit(2)


class Failure(Exception):
    pass


def complete(start, finish, operation):
    """Run the async mount operation with a cancellable and no UI fallback."""
    loop = GLib.MainLoop()
    cancel = Gio.Cancellable()
    result = []

    def done(_source, response, *_data):
        result.append(response)
        loop.quit()

    def expire():
        cancel.cancel()
        return GLib.SOURCE_REMOVE

    timer = GLib.timeout_add_seconds(25, expire)
    start(0, operation, cancel, done)
    loop.run()
    if cancel.is_cancelled():
        raise Failure(7)
    GLib.source_remove(timer)
    return finish(result[0])


def mount_share(file, request):
    operation = Gio.MountOperation()
    operation.set_password_save(Gio.PasswordSave.NEVER)
    prompted = False
    anonymous = False
    repeated = False

    def answer(op, _message, _user, default_domain, flags):
        nonlocal prompted, anonymous, repeated
        if prompted:
            repeated = True
            op.reply(Gio.MountOperationResult.ABORTED)
            return
        prompted = True
        anonymous = (not request["user"]
                     and bool(flags & Gio.AskPasswordFlags.ANONYMOUS_SUPPORTED))
        if not request["user"] and not anonymous:
            op.reply(Gio.MountOperationResult.ABORTED)
            return
        op.set_anonymous(anonymous)
        if not anonymous:
            op.set_username(request["user"])
            op.set_domain(request["domain"] or default_domain or "")
            op.set_password(request["password"])
        op.reply(Gio.MountOperationResult.HANDLED)

    operation.connect("ask-password", answer)
    try:
        created = complete(file.mount_enclosing_volume, file.mount_enclosing_volume_finish, operation)
        return created, anonymous
    except GLib.Error as error:
        if error.matches(Gio.io_error_quark(), Gio.IOErrorEnum.ALREADY_MOUNTED):
            return False, False
        if repeated or error.matches(Gio.io_error_quark(), Gio.IOErrorEnum.PERMISSION_DENIED):
            raise Failure(3)
        raise Failure(1)
    finally:
        request.pop("password", None)
        operation.set_password("")


def unmount(mount):
    # Never force a busy mount or ask the user to close another process.
    try:
        if not complete(mount.unmount_with_operation, mount.unmount_with_operation_finish, None):
            raise Failure(8)
    except GLib.Error:
        raise Failure(8)


def tracker(bus):
    # The GVfs tracker associates the FUSE path with a unique D-Bus backend
    # and object. A URI or mount name alone cannot distinguish a later remount.
    rows = bus.call_sync("org.gtk.vfs.Daemon", "/org/gtk/vfs/mounttracker",
                         "org.gtk.vfs.MountTracker", "ListMounts", None, None,
                         Gio.DBusCallFlags.NONE, 3000, None).unpack()[0]
    return {(row[0], row[1]): row for row in rows}


def field(spec, key):
    value = spec.get(key, b"")
    if isinstance(value, str):
        return value
    return bytes(value).rstrip(b"\0").decode("utf-8")


def identify(bus, mount, source, request):
    root = mount.get_root()
    if not root.has_uri_scheme("smb") or not root.equal(source):
        raise Failure(4)
    path = (root.get_path() or "").rstrip("/")
    if not path or os.path.dirname(path) != os.path.join(GLib.get_user_runtime_dir(), "gvfs"):
        raise Failure(6)
    if not os.path.basename(path).startswith("smb-share:") or os.path.realpath(path) != path:
        raise Failure(6)
    matches = [row for row in tracker(bus).values()
               if bytes(row[9]).rstrip(b"\0/") == os.fsencode(path)]
    if len(matches) != 1 or not matches[0][0].startswith(":"):
        raise Failure(6)
    row = matches[0]
    spec = row[10][1]
    if (field(spec, "type") != "smb-share" or
            field(spec, "server").casefold() != request["server"].casefold() or
            field(spec, "share").casefold() != request["share"].casefold() or
            field(spec, "user") != request["user"] or
            field(spec, "domain").casefold() != request["domain"].casefold()):
        raise Failure(4)
    return path, (row[0], row[1])


def open_folder(root, components):
    # Walk relative to an open directory and reject links, including the leaf.
    flags = os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC
    fd = os.open(root, flags)
    try:
        for name in components:
            if not name or name in (".", "..") or "/" in name or "\\" in name:
                raise Failure(5)
            child = os.open(name, flags, dir_fd=fd)
            os.close(fd)
            fd = child
        with os.scandir(fd) as entries:
            next(entries, None)
    finally:
        os.close(fd)


def run(request):
    if "smb" not in Gio.Vfs.get_default().get_supported_uri_schemes():
        raise Failure(2)
    user = quote(request["user"], safe="")
    if request["domain"]:
        user = quote(request["domain"], safe="") + ";" + user
    prefix = user + "@" if user else ""
    uri = "smb://" + prefix + request["server"] + "/" + quote(request["share"], safe="") + "/"
    source = Gio.File.new_for_uri(uri)
    bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    bus_id = bus.call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus",
                           "org.freedesktop.DBus", "GetId", None, None,
                           Gio.DBusCallFlags.NONE, 3000, None).unpack()[0]
    before = tracker(bus)
    release = request["release"]
    if release:
        expected = (release["owner"], release["object"])
        if release["bus"] != bus_id or expected not in before:
            return
        mount = source.find_enclosing_mount(None)
        _, current = identify(bus, mount, source, request)
        if current == expected:
            unmount(mount)
        return

    gvfs = os.path.join(GLib.get_user_runtime_dir(), "gvfs")
    if not os.path.ismount(gvfs):
        raise Failure(6)
    created, anonymous = mount_share(source, request)
    mount = source.find_enclosing_mount(None)
    path, current = identify(bus, mount, source, request)
    own = created and current not in before
    identity = {"bus": bus_id, "owner": current[0], "object": current[1]}
    # An unnamed desktop mount may be signed in as a different account.
    # Only reuse an anonymous session created by this running application.
    if not request["user"]:
        if not own and request.get("known_guest") != identity:
            raise Failure(4)
        if own and not anonymous:
            unmount(mount)
            raise Failure(4)
    try:
        open_folder(path, request["folder"])
    except (OSError, Failure):
        if own and current in tracker(bus):
            unmount(mount)
        raise Failure(5)
    token = identity if own else None
    print(json.dumps({"root": path, "created": token}))


try:
    run(json.load(sys.stdin.buffer))
except Failure as error:
    sys.exit(error.args[0])
except Exception:
    sys.exit(1)
