# Security

**Which version gets fixes:** only the newest one on the [Releases page](https://github.com/maferick/armchaircopy/releases).
Do you have an older one? Get the newest first, and see whether the problem is still there.

**Did you find a weakness?** That is something that a bad program or person could use against somebody who has this program.
Please tell it privately, so that it can be mended before everybody knows it:

1. Open the [Security tab](https://github.com/maferick/armchaircopy/security) of this project on GitHub. You need an account there.
2. Click **Report a vulnerability**.
3. Write which version you have, what goes wrong, and how to make it happen.

**Not in a public issue**, please. Anything else that does not work may go there.

This is a hobby project, so an answer can take some days.

## What an update checks

- **It asks GitHub, once a day at most**, whether there is a newer version: `https://api.github.com/repos/maferick/armchaircopy/releases/latest`.
  GitHub sees the internet address of your connection and the version of the program. No call sign, no name. You can turn it off.
- **Nothing is fetched without your click**, and then only from the Releases page of this project, over a secure connection that Windows checks.
- **The file has to fit its check sum** in `SHA256SUMS.txt` of that version, and has to tell the right version when it is asked. No other program can change
  it during those checks, up to the moment that it gets its place.
- **The old program stays until the window of the new one is there.** If that takes more than a minute, the old one comes back with your settings.

**What this does protect against:** a broken or changed download, and somebody in between on the internet.

**What it does not:** somebody who gets into the GitHub account of this project. The list of check sums comes from the same place as the program, so whoever can
change the one can change the other. There is no separate signature by the maker, and Windows does not warn you again for an update.
