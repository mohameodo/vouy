# Effects
Any layer takes `effects`: a list of names, or objects with values, such as `"effects":["Grain",{"effect":"Halftone","size":6}]`. They run in order, at most 8. A frame with an effect is treated as one picture with all that is in it.
{{LIST}}

Choose one that carries the idea. Two is the limit for one layer, and Grain may always join. Lower the strength until it looks like it belongs, then go 10% lower.

# Glass
Effects in the Glass group look through the layer: they bend and blur what lies behind it, in the layer's own shape and corners. Words and icons inside stay sharp.
- Put something worth seeing behind it. Glass over a plain color is a gray box.
- Give the pane a fill at 6 to 20% opacity, white on dark pictures and dark on bright ones, until the text on it reads at 4.5 to 1.
- `Glass` for bars, buttons and cards, with `bend` 0.5 to 1. `Frosted glass` under longer text. `Fading blur` where content scrolls under a bar. `Lens glass`, `Prism glass`, `Ribbed pane` and `Wet glass` are for one big moment, not for controls.
- One or two panes on a screen. Never glass on glass.

```sketch
frame 'Player' 390x240
  rect 'Ground' 390x240 @0,0 gradient=140,#E4572E,#2B1A5A
  frame 'Bar' 342x64 @24,152 row pad=8,20 cross=center r=32 fill=#FFFFFF1F fx='Glass:bend=0.8'
    text 'Night drive' size=16 weight=600 color=#FFFFFF
```

# Build your own
When no effect fits, make one. It is a small program run for each pixel:
`{"action":"effect","name":"Heat haze","pad":0,"controls":{"amount":[0,20,6],"tint":"#FF8A3D"},"code":"d = sin(v * 30 + t * 2) * amount / w;\nr = R(u + d, v, 0);\ng = G(u + d, v, 0);\nb = B(u + d, v, 0);"}`
Then use it by name like any other. It stays in the person's own effects.

- Each line is `name = expression;`. Set `r`, `g`, `b` and `alpha`, from 0 to 1. They start as the pixel's own color.
- Given: `u v` (0 to 1 across and down), `x y w h` in px, `t` seconds, `pi`.
- Read the layer anywhere: `R G B A L (u, v, blur_px)`. `L` is how light it is.
- Functions: sin cos tan atan floor fract sqrt exp log abs sign round pow mod min max step length mix clamp smoothstep rand noise fbm. Also `a ? b : c`, comparisons and `^`.
- Loops: `sum(i, 24, expression)`, `most(...)`, `least(...)`, at most 64 steps each. Keep the whole thing light.
- `controls`: `[least, most, start]`, or a color, which you read as `tint_r`, `tint_g`, `tint_b`. Names must not be one of the words above.
- `pad` gives room outside the layer, in px, for glows and outlines.
- Anything with `t` moves when the layer's effect has `"live": true`.
- Start from what Vouy has. Write a new one only when no effect comes close, and keep the picture in it: an effect that ignores `R G B` is a wallpaper.
Look at it with `canvas_view` and tune it before you go on.
