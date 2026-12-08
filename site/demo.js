// Plays the examples in the hero: the words as they were said, then the text
// Cotorra typed. Without this script, or with reduced motion, the page shows
// the first example as plain text. Screen readers always get that example as
// one sentence, and the button stops the movement for everyone else.
(() => {
  const demo = document.querySelector("[data-demo]");
  const source = document.getElementById("demo-examples");
  if (!demo || !source) return;
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;

  const examples = JSON.parse(source.textContent);
  const said = demo.querySelector("[data-said]");
  const typed = demo.querySelector("[data-typed]");
  const change = demo.querySelector("[data-change]");
  const toggle = demo.querySelector("[data-toggle]");
  const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

  let paused = false;
  const wait = async (ms) => {
    await sleep(ms);
    while (paused) await sleep(150);
  };

  toggle.hidden = false;
  toggle.addEventListener("click", () => {
    paused = !paused;
    toggle.textContent = paused ? toggle.dataset.play : toggle.dataset.pause;
    demo.toggleAttribute("data-paused", paused);
  });

  // One word or one letter at a time, so it reads as speech or as typing.
  const write = async (target, text, piece, pause) => {
    target.textContent = "";
    for (const part of text.match(piece)) {
      target.textContent += part;
      await wait(pause);
    }
  };

  const play = async () => {
    for (let i = 0; ; i = (i + 1) % examples.length) {
      const example = examples[i];
      // Paused before it began: leave the first example as it is written.
      await wait(0);
      demo.dataset.state = "listening";
      typed.textContent = "";
      change.textContent = "";
      await write(said, example.said, /\S+\s*/g, 170);
      await wait(350);
      demo.dataset.state = "typed";
      await write(typed, example.typed, /[\s\S]/g, 14);
      change.textContent = example.change;
      await wait(3200);
    }
  };

  // Start when the demo is on screen, and only once.
  new IntersectionObserver((entries, observer) => {
    if (!entries.some((entry) => entry.isIntersecting)) return;
    observer.disconnect();
    play();
  }).observe(demo);
})();
