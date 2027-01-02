# Pictures
Get real high-res photos with `media_generate`: use `modality: "image_search"` with 2-4 clear keywords (e.g. `"90s fashion editorial"`, `"minimalist ceramic vase"`, `"city street aerial"`) — it downloads real photos locally and returns `path` for `image_src`. Use `modality: "image"` to generate bespoke art (it automatically falls back to real photo search if no paid image key is connected). Never give up and swap photography for 3D placeholders.
Ask for a picture like an art director: subject and action, place, light and time of day, lens or view, palette, and where the empty space for the title is. Leave out words like stunning or 4k. Never ask for text inside the picture; set the text on the canvas.

Edit without making a new one:
- `picture_cutout` `{"id"}` removes the background and keeps the subject.
- Light and color: effect `Adjust` with `light`, `contrast`, `color`, `hue`, `warmth`, `fade`.
- Moods: `Two colors` in the brand's colors makes mixed photos belong together. `Black and white`, `Warm film`, `Cold night`, `Grain`.
- Crop with the box: the picture fills it. Use `toggle_mask` for any other shape.
- A dark `gradient` rectangle over the part under the title keeps words readable.
Use the same treatment on every photo of a page.
