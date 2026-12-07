"use strict";

const story = document.querySelector(".story");
const stage = story.querySelector(".story-stage");
const stageTitle = story.querySelector(".stage-caption span");
const steps = Array.from(story.querySelectorAll(".step"));
const desktopMotion = matchMedia("(min-width: 850px) and (min-height: 580px) and (prefers-reduced-motion: no-preference)");
const hero = document.querySelector(".hero");
let stageImages = [];
let active = -1;
let frame = 0;

function updateScroll() {
  frame = 0;
  if (!desktopMotion.matches) return;

  const heroBounds = hero.getBoundingClientRect();
  if (heroBounds.bottom > 0 && heroBounds.top < innerHeight) {
    const progress = Math.min(1, Math.max(0, -heroBounds.top / heroBounds.height));
    hero.style.setProperty("--hero-scale", (1 + progress * 0.055).toFixed(4));
  }

  const storyBounds = story.getBoundingClientRect();
  if (storyBounds.bottom < 0 || storyBounds.top > innerHeight) return;
  const readingLine = innerHeight * 0.53;
  const index = steps.findIndex((step) => step.getBoundingClientRect().bottom >= readingLine);
  const next = index < 0 ? steps.length - 1 : index;
  if (next === active) return;

  stageImages[active]?.classList.remove("is-active");
  stageImages[next].classList.add("is-active");
  stageTitle.textContent = steps[next].querySelector(".feature-label").textContent;
  active = next;
}

function scheduleScroll() {
  if (!frame && desktopMotion.matches) frame = requestAnimationFrame(updateScroll);
}

function setMotion() {
  const enabled = desktopMotion.matches;
  if (enabled && !stageImages.length) {
    stageImages = steps.map((step) => {
      const image = step.querySelector("img").cloneNode();
      image.alt = "";
      image.decoding = "async";
      stage.append(image);
      return image;
    });
  }
  document.documentElement.classList.toggle("story-ready", enabled);
  if (enabled) scheduleScroll();
  else hero.style.removeProperty("--hero-scale");
}

desktopMotion.addEventListener("change", setMotion);
addEventListener("scroll", scheduleScroll, { passive: true });
addEventListener("resize", scheduleScroll, { passive: true });
setMotion();

const dialog = document.querySelector(".preview-dialog");
const dialogImage = dialog.querySelector("img");
let returnFocus;
document.querySelectorAll("[data-preview]").forEach((link) => {
  link.addEventListener("click", (event) => {
    if (event.button || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    if (typeof dialog.showModal !== "function") return;
    event.preventDefault();
    dialogImage.src = link.href;
    dialogImage.alt = link.querySelector("img").alt;
    dialog.querySelector("figcaption").textContent = dialogImage.alt;
    returnFocus = link;
    dialog.showModal();
  });
});
dialog.querySelector("button").addEventListener("click", () => dialog.close());
dialog.addEventListener("click", (event) => {
  if (event.target === dialog) dialog.close();
});
dialog.addEventListener("close", () => returnFocus?.focus({ preventScroll: true }));

const repository = "junyi-deep/simple-snip";
const api = `https://api.github.com/repos/${repository}/releases/latest`;
const controller = new AbortController();
const releaseTimeout = setTimeout(() => controller.abort(), 4000);

fetch(api, { signal: controller.signal })
  .then((response) => response.ok ? response.json() : null)
  .then((release) => {
    if (!Array.isArray(release?.assets)) return;
    const targets = [
      ["macos", "_macos-arm64", ".dmg"],
      ["windows", "_win-amd64", ".zip"],
    ];
    for (const [platform, architecture, extension] of targets) {
      const asset = ["", "_unsigned"]
        .map((variant) => release.assets.find((candidate) =>
          candidate.name?.endsWith(architecture + variant + extension)))
        .find(Boolean);
      const destination = asset?.browser_download_url;
      if (typeof destination === "string" &&
          destination.startsWith(`https://github.com/${repository}/releases/download/`)) {
        document.querySelector(`[data-platform="${platform}"]`).href = destination;
      }
    }
  })
  .catch(() => {})
  .finally(() => clearTimeout(releaseTimeout));
