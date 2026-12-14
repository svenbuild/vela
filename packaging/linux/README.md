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

## Uninstall

Turn off "Set Vela as the default file manager" before removing Vela. It
restores the previous folder handler and removes the files below. If Vela is
already gone, delete them by hand:

- `~/.local/share/dbus-1/services/org.freedesktop.FileManager1.service`, only
  if its `Exec=` line ends with `--file-manager-service`
- `~/.config/io.github.svenbuild.Vela/previous-directory-handler` (it names the
  previous handler; set it again with `xdg-mime default <name> inode/directory`)
- the `inode/directory=io.github.svenbuild.Vela.desktop` line in
  `~/.config/mimeapps.list`

## File dialog (xdg-desktop-portal)

Packages install `vela.portal` to `share/xdg-desktop-portal/portals` and
`org.freedesktop.impl.portal.desktop.vela.service` to `share/dbus-1/services`
(`install.sh` does both). The portal uses Vela only after the setting "Use Vela
for Open and Save dialogs" puts `vela` first in the `FileChooser` line of the
portal configuration (see [DECISIONS](../../docs/DECISIONS.md)).

- NixOS: add Vela to `xdg.portal.extraPortals`; the portal there reads backends
  only from that list.
- Firefox asks the portal only with `widget.use-xdg-desktop-portal.file-picker`
  set to `1` in `about:config`.
- The dialog opens centered without a parent window (Hyprland has no
  xdg-foreign); a tiling compositor may need a float rule for it.

To undo by hand, remove `vela;` from the `org.freedesktop.impl.portal.FileChooser`
line in `~/.config/xdg-desktop-portal/*portals.conf` and restart the portal
(`systemctl --user restart xdg-desktop-portal`).
