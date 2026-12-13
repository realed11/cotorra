// Plays the page's animated scenes.
//
// A scene is an element with `data-scene` and `data-steps`, the time in
// milliseconds each step lasts. An element inside it with `data-at="2-5 8-9"`
// has the class `on` while the step is in one of those ranges (the end is
// excluded; a lone number means "from there on"). The styles do the rest: they
// only hide or move anything under `html.anim`, which the page sets before the
// first paint when motion is allowed. Without it every element shows its final
// state, which is what a visitor without JavaScript or with reduced motion
// gets.
//
// A scene runs while it is on screen, the tab is visible and the visitor has
// not paused it. `data-once` plays it a single time. A radio button with
// `data-seek` is checked when its step comes and takes the scene there when
// the visitor picks it; `data-hold` then pauses the scene, so a choice stays.
// `data-replay` starts the scene again whenever a control in it changes.

const root = document.documentElement;
const reduced = window.matchMedia("(prefers-reduced-motion: reduce)");

type Part = { el: HTMLElement; ranges: [number, number][] };

function ranges(text: string): [number, number][] {
  return text
    .trim()
    .split(/\s+/)
    .map((range) => {
      const [from, to] = range.split("-");
      return [Number(from), to === undefined ? Infinity : Number(to)];
    });
}

class Scene {
  private readonly steps: number[];
  private readonly parts: Part[];
  private readonly radios: HTMLInputElement[];
  private readonly button: HTMLButtonElement | null;
  private readonly once: boolean;
  private step = 0;
  private timer = 0;
  private since = 0;
  private left = 0;
  private paused = false;
  private over = false;
  seen = false;

  constructor(private readonly el: HTMLElement) {
    const own = <T extends HTMLElement>(selector: string) =>
      [...el.querySelectorAll<T>(selector)].filter(
        (child) => child.closest("[data-scene]") === el,
      );
    this.steps = el.dataset.steps!.split(",").map(Number);
    this.once = "once" in el.dataset;
    this.parts = own("[data-at]").map((part) => ({
      el: part,
      ranges: ranges(part.dataset.at!),
    }));
    this.radios = own<HTMLInputElement>("input[data-seek]");
    this.button = own<HTMLButtonElement>(".pp")[0] ?? null;
    this.button?.addEventListener("click", () => {
      this.paused = !this.paused;
      if (!this.paused && this.over) this.restart();
      this.update();
    });
    el.addEventListener("change", (event) => {
      if (!root.classList.contains("anim")) return;
      const seek = (event.target as HTMLElement).dataset.seek;
      if (seek !== undefined) {
        this.show(Number(seek));
        this.over = false;
        if ("hold" in el.dataset) this.paused = true;
      } else if ("replay" in el.dataset) this.restart();
      else return;
      this.update();
    });
    this.show(0);
    this.update();
  }

  private restart() {
    this.over = false;
    this.show(0);
  }

  private show(step: number) {
    this.step = step;
    this.left = this.steps[step];
    this.el.dataset.step = String(step);
    for (const { el, ranges } of this.parts)
      el.classList.toggle(
        "on",
        ranges.some(([from, to]) => step >= from && step < to),
      );
    const current = this.radios.findLast(
      (radio) => Number(radio.dataset.seek) <= step,
    );
    if (current && !current.checked) current.checked = true;
  }

  /** Starts or stops the clock to match what the scene should be doing. */
  update() {
    if (this.timer) {
      window.clearTimeout(this.timer);
      this.timer = 0;
      this.left -= performance.now() - this.since;
    }
    const still = !root.classList.contains("anim");
    const paused = this.paused || this.over;
    this.el.classList.toggle("paused", !still && paused);
    if (this.button) {
      this.button.hidden = still;
      const label = paused
        ? this.button.dataset.play
        : this.button.dataset.pause;
      this.button.setAttribute("aria-label", label!);
    }
    const running = !still && !paused && this.seen && !document.hidden;
    this.el.classList.toggle("running", running);
    if (!running) return;
    this.since = performance.now();
    this.timer = window.setTimeout(
      () => {
        this.timer = 0;
        if (this.step + 1 < this.steps.length) this.show(this.step + 1);
        else if (this.once) this.over = true;
        else this.show(0);
        this.update();
      },
      Math.max(0, this.left),
    );
  }
}

const scenes = new Map<Element, Scene>();
for (const el of document.querySelectorAll<HTMLElement>("[data-scene]"))
  scenes.set(el, new Scene(el));
// Tells the page's first script that the scenes are being played, so it keeps
// the animated styles on.
root.dataset.scenes = "";

const watcher = new IntersectionObserver(
  (entries) => {
    for (const entry of entries) {
      const scene = scenes.get(entry.target)!;
      scene.seen = entry.isIntersecting;
      scene.update();
    }
  },
  { threshold: 0.25 },
);
for (const el of scenes.keys()) watcher.observe(el);

// A heading or a block comes in once, the first time it is scrolled to.
const reveal = new IntersectionObserver(
  (entries) => {
    for (const entry of entries) {
      if (!entry.isIntersecting) continue;
      entry.target.classList.add("in");
      reveal.unobserve(entry.target);
    }
  },
  { threshold: 0.2, rootMargin: "0px 0px -8% 0px" },
);
for (const el of document.querySelectorAll("[data-reveal]")) reveal.observe(el);

const refresh = () => scenes.forEach((scene) => scene.update());
document.addEventListener("visibilitychange", refresh);
reduced.addEventListener("change", () => {
  root.classList.toggle("anim", !reduced.matches);
  refresh();
});
