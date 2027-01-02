# Effects on the web
Vouy's effects run on web pages too, in a small WASM engine of about 50 KB. The page holds a packed form of the effect, not its code.

- On the canvas, set `:live` on an effect so it moves, then export HTML or Website. Layers that move come out as `<img data-vouy data-from data-wide>` with a still picture, and the script swaps in a canvas. Without WASM, or for people who ask for less motion, the still picture stays.
- Packed is hard to read, not impossible. Never put a secret in an effect.
- Few at once: one or two moving layers in view, each under 700 px wide. The engine pauses what is off screen.

# Glass in code
- Base: `backdrop-filter: blur(14px) saturate(1.4)`, fill `rgb(255 255 255 / .1)` on dark or `rgb(20 20 24 / .06)` on light, and `box-shadow: inset 0 1px 0 rgb(255 255 255 / .35)` for the lit edge.
- Bent edge: an SVG filter with `feImage` and `feDisplacementMap`, used as `backdrop-filter: url(#bend)`. It works in Chromium only, so keep the base under it.
- Fading blur: the same blur with `mask-image: linear-gradient(to top, #000, transparent)`.
- Put something behind it, keep text at 4.5 to 1 over the brightest spot, and give a solid fill under `prefers-reduced-transparency`.
- Never animate the blur. Move the pane with `transform`.

# Writing an effect
- Use a ready one first. Write one only when none comes close.
- Keep the picture in it, expose two to five controls with plain names, and choose starting values that look finished.
- Test it on a light picture, a dark one, at 200 px and at 1400 px.
- In WebGL on a page: one canvas, `powerPreference: "low-power"`, pixel ratio at most 2, stop when hidden, and a still picture when WebGL fails.
