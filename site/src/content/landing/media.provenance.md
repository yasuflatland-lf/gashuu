# Landing demo media

The demos show excerpts from [Pepper&Carrot](https://www.peppercarrot.com/) by David Revoy,
licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).

## Original reference inputs (SHA-256)

- `gashuu-preview.html` — `66182a921fc9c2b94102d89e499df482e47eea662b239b996e4dbdc0f8c95271`
- `gashuu-films.zip` — `51e9ff9057e3fbaca378a9d5122d0a757c33ada38e0b04a47e94f0b710992767`

The new hero recording supersedes the hero embedded in the original HTML.
For the features, all nine decoded values from `.plate .demo` (`img[src]`, `data-h264`
and `data-vp9`) match the canonical ZIP members byte for byte.

## Files in `assets/demos/`

Use `object-fit: contain` in the approved 900:634 hero and 1280:792 feature frames.
Pixel dimensions below are decoded sizes. The hero uses twice the display resolution.

| File        | Source                   | SHA-256                                                            | Format | Pixels    | fps | Duration |
| ----------- | ------------------------ | ------------------------------------------------------------------ | ------ | --------- | --- | -------- |
| hero.png    | gashuu 1.5.1 first frame | `95fcbd0d37322d3335496aa4641747e6f5c2144d2d2ca2414cb562fa2d4120b1` | PNG    | 1800×1268 | —   | —        |
| hero.mp4    | gashuu 1.5.1 capture     | `d272ec702da2ecf94b7cde00438ffe5103fa9820adf5b3ebe03b4d2a2a33da65` | H.264  | 1800×1268 | 30  | 12 s     |
| hero.webm   | gashuu 1.5.1 capture     | `db5d17cb851fd2db1e659f418ea5c73d414631f425663a5ec5f3c02069539fcc` | VP9    | 1800×1268 | 30  | 12 s     |
| spread.jpg  | `clips/spread.jpg`       | `d865a5df78eba1712376b4c78da875bb67415b52c8e1466c2086bc98c18fa35d` | JPEG   | 1280×792  | —   | —        |
| spread.mp4  | `clips/spread.mp4`       | `a83b1b801e61fe3026bc2867889bf2284d25962f8781502e449304ee7081e6bc` | H.264  | 1280×792  | 24  | 5 s      |
| spread.webm | `clips/spread.webm`      | `7b02fc989620cfd94c105285c6b71c4b11a5e03f7a424628450b728c3274c665` | VP9    | 1280×792  | 24  | 5 s      |
| zoom.jpg    | `clips/zoom.jpg`         | `211f1872cb53af324f4620999e113eec50933303d493d0cdfe9ef169df7adfef` | JPEG   | 1280×792  | —   | —        |
| zoom.mp4    | `clips/zoom.mp4`         | `6ab73df27c1e99efeffdf1fdd2ec8d9c6701f1be0b441928ba1e252a68ec6a6a` | H.264  | 1280×792  | 24  | 4 s      |
| zoom.webm   | `clips/zoom.webm`        | `b811a78cb9268f6b2b886a1184bc8c65930bd147b16b837f342e70ac18320edf` | VP9    | 1280×792  | 24  | 4 s      |
| resume.jpg  | `clips/resume.jpg`       | `a2e31a20ae4afe4eceb1a57f01263a76e1229f91925124dfc85c006b1d3a9c04` | JPEG   | 1280×792  | —   | —        |
| resume.mp4  | `clips/resume.mp4`       | `796a93ab6f8846d1fd837a7c7bc5f9270b68948fc8a8a4cae165f93c9c069105` | H.264  | 1280×792  | 24  | 8 s      |
| resume.webm | `clips/resume.webm`      | `6259c1f5abaae83d9923f35652aa59eeaa609f6e272b069dd464ec7f4bf2e30b` | VP9    | 1280×792  | 24  | 8 s      |

## Hero recording

An isolated build of gashuu 1.5.1 at `b7f588a0bbd8cb0322429a3bf176f21813ea8a5a`
rendered a 900×634 logical viewer at 2× scale with the Slint software renderer.
The recording excludes OS window decorations and the system pointer.
The demo book uses Japanese pages from [Episode 6](https://www.peppercarrot.com/ja/webcomic/ep06_The-Potion-Contest.html)
P01–P04 followed by [Episode 3](https://www.peppercarrot.com/ja/webcomic/ep03_The-secret-ingredients.html)
P02–P07, scaled to fit right-to-left paired spreads.

The viewer opens pages 5–6, selects page 3 from the thumbnail strip, drags the slider
to page 7, hides the controls and returns to pages 5–6. Timing is edited for the demo.
The PNG uses the first raw frame. Both silent 360-frame videos use the same source
frames, encoded independently as H.264 (CRF 17) and VP9 (CRF 25).

## Feature excerpts

The ZIP's `prepare.py` assembles English pages in this order with standalone cover mode.

- [Episode 1](https://www.peppercarrot.com/en/webcomic/ep01_Potion-of-Flight.html) — P03, P01, P02
- [Episode 2](https://www.peppercarrot.com/en/webcomic/ep02_Rainbow-potions.html) — P01–P05
- [Episode 4](https://www.peppercarrot.com/en/webcomic/ep04_Stroke-of-genius.html) — P01, P01, P02, P03, P04, P06, P07, P08

The app scales pages to fit the viewport. The 1280×792 captures exclude OS window chrome.

- **Spread** widens the window from 580 to 1280 px, padding narrow frames on both sides
  with the background. The D key switches to a two-page spread.
- **Zoom** magnifies the right page to 3.35× and drags left, cropping the view to the viewport.
- **Resume** switches from right-to-left episode 4 to left-to-right episode 2, then returns
  to the saved page and spread in episode 4.

As documented in `record.py`, the MP4s use H.264 at CRF 17. Each JPEG is a single MP4
frame taken at 4.3 s (spread), 3.7 s (zoom) or 1.45 s (resume). The ZIP's `webm.sh`
encodes the MP4s as VP9 at CRF 28.

The source archive and HTML, raw pages, intermediate frames, capture tools and build caches
stay outside Git and the deployed site.
