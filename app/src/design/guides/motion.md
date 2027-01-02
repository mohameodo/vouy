# Motion
Set `motion` on a layer: `{"preset":"...","delay_ms":0,"duration_ms":600}`.
- Arrive: `fade_in`, `slide_up`, `slide_down`, `slide_left`, `slide_right`, `scale_spring`, `pop`, `zoom_out`
- Go on forever: `float`, `pulse`, `sway`
- On hover: `hover_lift` with `hover_scale` and `hover_y`

The quick way is one command: `{"action":"animate","ids":["<page>"],"preset":"slide_up"}`. It brings the parts of a page in one by one from top to bottom. Then change what should stand out, such as `zoom_out` on the main picture and `pop` on one sticker.

Order tells the story: ground, title, picture, details, action. Steps of 40 to 80 ms, all there within 1.2 seconds. Use one family of moves on a page. Float and sway are for one or two loose objects, never for text or buttons. Hover belongs on cards and buttons.
Effects can move too: give one `"live": true`. Use it once on a page. It works best on Aurora, Mesh gradient, Smoke, Ripple distort, Light rays and Water light.
Present plays it here. The website and React exports carry it along.
