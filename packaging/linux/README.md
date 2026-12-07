# Linux desktop integration

Install `io.github.svenbuild.Vela.desktop` in the package's `share/applications` directory.
Make `vela` available on the user's PATH and install the icon under the same ID.
If the executable is outside `/usr/bin`, substitute its absolute path in the D-Bus service file.

`org.freedesktop.FileManager1` is a shared session bus name, so packages do not
install the service file system-wide. The setting "Set Vela as the default file
manager" writes a user-level copy with the running executable to
`$XDG_DATA_HOME/dbus-1/services` (normally `~/.local/share/dbus-1/services`) and
removes it again when turned off. Vela also claims the name at runtime while it
is the default directory handler.
