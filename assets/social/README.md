# Social preview image

GitHub shows `preview.png` when someone shares a link to the repository.
`preview.html` is its source, and it uses the icon in `assets/icon`.

To redraw it after a change, run this from Git Bash in this folder:

```sh
"/c/Program Files (x86)/Microsoft/Edge/Application/msedge.exe" --headless=new --disable-gpu \
  --hide-scrollbars --force-device-scale-factor=1 --window-size=1280,640 \
  --user-data-dir="$(cygpath -w "$(mktemp -d)")" \
  --screenshot="$(pwd -W)/preview.png" "file:///$(pwd -W)/preview.html"
```

Then upload `preview.png` by hand under **Settings** > **General** > **Social
preview** in the repository. GitHub has no API for it. Check that it reads well
at 400 pixels wide, about the size people see.
