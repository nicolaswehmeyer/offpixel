# If something goes wrong

Oxolight never writes to the TV's system partition. Whatever happens, one of these brings LG's software back.

1. **The picture is there, but Oxolight misbehaves.** Open the Mac app and choose *Remove from TV*.
2. **No usable picture.** The TV still answers in the network, because SSH does not depend on Oxolight. The Mac app
   works as above. By hand:

   ```sh
   ssh -i ~/Library/Application\ Support/Oxolight/id_ed25519 root@<tv>
   sh /var/lib/webosbrew/oxolight/uninstall.sh --reboot
   ```

3. **It hangs while starting.** Turn the TV off at the socket and on again. The Homebrew Channel notices that the last start
   did not finish and skips every hook once, so LG's software appears. If the screen stays dark, press the
   input key on the remote and choose any input. Remove Oxolight before the next restart. In this mode telnet is open to
   everyone in your network.
4. **Nothing helps.** A factory reset in LG's menu removes everything, root included.

## Never do this

- Do not stop `legacy-broadcast` or `utp`. The HDMI inputs run through them and stay black until the TV restarts.
- Do not set Oxolight as the last input in `/var/lib/eim/lastinput`. The app manager then refuses to start it.
- Do not install LG's Developer Mode app on a rooted TV.
