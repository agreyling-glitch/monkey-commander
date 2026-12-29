// All tours, guide articles and package links are ordinary HTML without JS.
const main = document.querySelector("#main");
const home = document.querySelector("#features");
const nav = document.querySelector("#navigation");
const menu = document.querySelector(".mc-menu");
const byId = id => document.getElementById(id);
const baseTitle = document.title;
const aliases = { "in-development": "whats-new", "next-title": "whats-new", portable: "download" };

document.querySelector(".skip").addEventListener("click", event => {
  event.preventDefault();
  main.focus();
  main.scrollIntoView();
});

function toggleMenu(open) {
  menu.setAttribute("aria-expanded", String(open));
  nav.classList.toggle("mc-floating", open);
}

menu.hidden = false;
menu.addEventListener("click", () => {
  const open = menu.getAttribute("aria-expanded") !== "true";
  toggleMenu(open);
  if (open) nav.querySelector("a").focus();
});
document.addEventListener("keydown", event => {
  if (event.key === "Escape" && nav.classList.contains("mc-floating")) {
    toggleMenu(false);
    menu.focus();
  }
});
document.addEventListener("click", event => {
  if (!menu.contains(event.target)) toggleMenu(false);
});
matchMedia("(max-width: 665px)").addEventListener("change", () => toggleMenu(false));

function prepareScreenshot(button) {
  const image = byId(button.getAttribute("aria-controls")).querySelector("img");
  if (image) image.loading = "eager";
}

// Both screenshot tours and the package selector keep their own selection.
function select(button) {
  for (const sibling of button.parentElement.children) {
    sibling.setAttribute("aria-pressed", String(sibling === button));
    const panel = byId(sibling.getAttribute("aria-controls"));
    panel.hidden = sibling !== button;
    if (!panel.hidden && !panel.parentElement.hidden) prepareScreenshot(button);
  }
}

for (const group of document.querySelectorAll('[role="group"]')) {
  const buttons = [...group.querySelectorAll("button[aria-controls]")];
  if (!buttons.length) continue;
  group.hidden = false;
  select(buttons[0]);
  buttons.forEach((button, index) => {
    button.addEventListener("pointerenter", () => prepareScreenshot(button), { once: true });
    button.addEventListener("focus", () => prepareScreenshot(button), { once: true });
    button.addEventListener("click", () => {
      select(button);
      if (button.closest("#download")) {
        const hash = index ? "#portable" : "#download";
        if (location.hash !== hash) history.replaceState(null, "", hash);
      }
    });
    button.addEventListener("keydown", event => {
      const offset = { ArrowLeft: -1, ArrowRight: 1 }[event.key];
      if (!offset) return;
      event.preventDefault();
      const next = buttons[(index + offset + buttons.length) % buttons.length];
      next.focus();
      next.click();
    });
  });
}

const query = document.querySelector(".mc-query input");
const topics = [...byId("topics").children].map(link => ({
  link,
  text: [...byId(link.hash.slice(1)).querySelectorAll("h2, p")].map(node => node.textContent).join(" ").toLowerCase()
}));
const pages = document.querySelector(".mc-pages");
const [previous, count, next] = pages.children;
const perPage = 7;
let start = 0;

function listTopics(offset) {
  const terms = query.value.toLowerCase().trim().split(/\s+/);
  const matches = topics.filter(topic => terms.every(term => topic.text.includes(term)));
  start = Math.max(0, offset);
  const end = Math.min(start + perPage, matches.length);
  for (const topic of topics) topic.link.hidden = true;
  for (const topic of matches.slice(start, end)) topic.link.hidden = false;
  previous.hidden = start === 0;
  next.hidden = end === matches.length;
  count.textContent = end ? (start + 1) + "–" + end + " of " + matches.length :
    "No matching topics. Try a shorter term.";
}

query.parentElement.hidden = false;
pages.hidden = false;
listTopics(0);
query.addEventListener("input", () => listTopics(0));
previous.addEventListener("click", () => listTopics(start - perPage));
next.addEventListener("click", () => listTopics(start + perPage));

const choices = [...document.querySelectorAll(".tour-choice")];
function showPreview(hash) {
  const current = choices.find(choice => choice.hash === hash) || choices[0];
  for (const choice of choices) {
    byId(choice.hash.slice(1)).hidden = choice !== current;
    if (choice === current) choice.setAttribute("aria-current", "true");
    else choice.removeAttribute("aria-current");
  }
}

function showView(focus) {
  const id = location.hash.slice(1);
  const target = byId(Object.hasOwn(aliases, id) ? aliases[id] : id);
  const section = [...main.children].find(child => child.contains(target)) || home;
  for (const child of main.children) child.hidden = child !== section;
  const tour = id === "features" || Boolean(target?.closest("#features .mc-tour-body"));
  home.classList.toggle("mc-view", tour);
  home.querySelector(".mc-landscape").hidden = tour;
  home.querySelector(".mc-tour-intro").hidden = !tour;
  home.querySelector(".mc-more").hidden = !tour;
  if (section.id === "workspace") showPreview(location.hash);
  if (section.id === "download") {
    select(section.querySelector(id === "portable" ? '[aria-controls="package-zip"]' : '[aria-controls="package-msi"]'));
  }
  if (target?.matches(".mc-tour-body")) select(document.querySelector('[aria-controls="' + target.id + '"]'));

  const guide = section.matches(".mc-article, #user-guide, #quick-start");
  const active = guide ? "quick-start" : section.id === "whats-new" ? "whats-new" :
    tour || section.matches("#workspace, #ultimate-preview") ? "features" : "";
  for (const link of nav.children) {
    if (link.hash.slice(1) === active) link.setAttribute("aria-current", "page");
    else link.removeAttribute("aria-current");
  }
  const heading = section.querySelector("h2")?.textContent;
  document.title = section === home && !tour ? baseTitle : heading + " — Monkey Commander";
  if (focus) main.focus({ preventScroll: true });
  if (target?.matches(".preview") && matchMedia("(max-width: 740px)").matches) {
    target.scrollIntoView({ block: "start" });
  } else {
    window.scrollTo(0, 0);
  }
}

document.documentElement.classList.add("enhanced");
showView(false);
window.addEventListener("hashchange", () => showView(true));

async function checkVersion(installed) {
  const status = document.getElementById("update-status");
  const valid = /^\d{1,6}\.\d{1,6}\.\d{1,6}$/;
  if (!valid.test(installed)) return;
  status.hidden = false;
  status.textContent = "Checking for updates…";
  try {
    const response = await fetch("downloads/version.json", { cache: "no-store" });
    if (!response.ok) throw new Error();
    const { version } = await response.json();
    if (typeof version !== "string" || !valid.test(version)) throw new Error();
    const current = installed.split(".").map(Number);
    const latest = version.split(".").map(Number);
    const i = current.findIndex((part, i) => part !== latest[i]);
    if (i === -1) status.textContent = `You're up to date with Monkey Commander ${version}.`;
    else if (latest[i] > current[i]) status.textContent = `Monkey Commander ${version} is available. You're running ${installed}.`;
    else status.textContent = `Your version (${installed}) is newer than the published release (${version}).`;
  } catch {
    status.textContent = "Couldn’t check the published version. Refresh the page to try again.";
  }
}
checkVersion(new URLSearchParams(location.search).get("installed"));

// Keep the direct screenshot link usable without dialog support and for new tabs.
const viewer = document.getElementById("screenshot-viewer");
if (viewer.showModal) {
  const canvas = viewer.querySelector("[role=region]");
  const zoom = viewer.querySelector("[type=button]");
  const title = viewer.querySelector("#viewer-title");
  function setActualSize(actual) {
    canvas.classList.toggle("actual-size", actual);
    zoom.textContent = actual ? "Fit to window" : "Actual size";
    canvas.scrollTo(0, 0);
  }
  for (const link of document.querySelectorAll(".tour-shot, .mc-photo")) {
    link.setAttribute("aria-haspopup", "dialog");
    link.addEventListener("click", event => {
      if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
      event.preventDefault();
      const thumbnail = link.querySelector("img");
      const screenshot = thumbnail.cloneNode();
      screenshot.loading = "eager";
      title.textContent = link.dataset.title;
      const { width, height } = screenshot;
      canvas.style.setProperty("--native-width", width + "px");
      canvas.style.setProperty("--ratio", width / height);
      canvas.replaceChildren(screenshot);
      setActualSize(false);
      viewer.showModal();
      // Prefer native resolution if fitting a short viewport would shrink the preview.
      if (screenshot.clientWidth <= thumbnail.clientWidth && width > screenshot.clientWidth) {
        setActualSize(true);
      }
    });
  }
  zoom.addEventListener("click", () => setActualSize(!canvas.classList.contains("actual-size")));
  viewer.addEventListener("click", event => {
    if (event.target === viewer) viewer.close();
  });
}
