const MOST = 220000;
const still = matchMedia("(prefers-reduced-motion: reduce)");
const bytes = (text) => Uint8Array.from(atob(text), (c) => c.charCodeAt(0));

const picture = (src) =>
  new Promise((done, fail) => {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => done(img);
    img.onerror = fail;
    img.src = src;
  });

export async function start(wasm, root = document) {
  const { instance } = await (wasm instanceof Uint8Array ? WebAssembly.instantiate(wasm) : WebAssembly.instantiateStreaming(fetch(wasm)));
  const run = instance.exports;
  const all = [...root.querySelectorAll("[data-vouy]")].map((el) => play(run, el).catch(() => () => {}));
  const stops = await Promise.all(all);
  return () => stops.forEach((stop) => stop());
}

async function play(run, el) {
  const look = bytes(el.dataset.vouy);
  const at = run.a(look.length);
  new Uint8Array(run.memory.buffer, at, look.length).set(look);
  const scene = run.o(at, look.length);
  if (!scene) return () => {};
  const img = await picture(el.dataset.from);
  const wide = Number(el.dataset.wide) || img.width;
  const k = Math.min(1, Math.sqrt(MOST / (img.width * img.height)));
  const w = Math.max(1, Math.round(img.width * k));
  const h = Math.max(1, Math.round(img.height * k));
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext("2d");
  ctx.drawImage(img, 0, 0, w, h);
  const pixels = ctx.getImageData(0, 0, w, h);
  const into = run.p(scene, w, h, w / wide);
  new Uint8Array(run.memory.buffer, into, pixels.data.length).set(pixels.data);
  canvas.className = el.className;
  canvas.id = el.id;
  canvas.style.cssText = el.style.cssText;
  canvas.setAttribute("role", "img");
  canvas.setAttribute("aria-label", el.alt ?? "");

  const draw = (time) => {
    const from = run.d(scene, time);
    pixels.data.set(new Uint8Array(run.memory.buffer, from, pixels.data.length));
    ctx.putImageData(pixels, 0, 0);
  };
  const began = performance.now();
  draw(0);
  el.replaceWith(canvas);

  let seen = false;
  let frame = 0;
  let next = 0;
  const tick = (now) => {
    frame = seen && !still.matches ? requestAnimationFrame(tick) : 0;
    if (now < next) return;
    const from = performance.now();
    draw((now - began) / 1000);
    next = now + Math.max(33, (performance.now() - from) * 2);
  };
  const wake = () => {
    if (!frame && seen && !still.matches) frame = requestAnimationFrame(tick);
  };
  const watch = new IntersectionObserver((e) => {
    seen = e[e.length - 1].isIntersecting;
    wake();
  });
  watch.observe(canvas);
  still.addEventListener("change", wake);
  return () => {
    watch.disconnect();
    still.removeEventListener("change", wake);
    cancelAnimationFrame(frame);
    run.c(scene);
  };
}
