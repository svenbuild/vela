# Linux desktop integration

Install `io.github.svenbuild.Vela.desktop` in the package's `share/applications` directory.
Make `vela` available on the user's PATH and install the icon under the same ID.
If the executable is outside `/usr/bin`, substitute its absolute path in the D-Bus service file.

`org.freedesktop.FileManager1` is a shared session bus name. For activation
while Vela is closed, install the service file in the user's
`$XDG_DATA_HOME/dbus-1/services` (normally `~/.local/share/dbus-1/services`)
when they choose Vela as their file manager or enable its FileManager1
service. Remove that user-level service file when switching to another
provider. Vela also registers its service at runtime when enabled or
configured as the default directory handler.
