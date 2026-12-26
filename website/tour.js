const choices = [...document.querySelectorAll(".tour-choice")];
const previews = choices.map(choice => document.getElementById(choice.hash.slice(1)));

function showPreview(hash) {
  const index = choices.findIndex(choice => choice.hash === hash);
  if (index < 0) return;
  for (const [i, preview] of previews.entries()) {
    preview.hidden = i !== index;
    if (i === index) choices[i].setAttribute("aria-current", "true");
    else choices[i].removeAttribute("aria-current");
  }
}

showPreview(choices.some(choice => choice.hash === location.hash) ? location.hash : choices[0].hash);

// Reveal the target before the browser follows a deep link into the tour.
document.addEventListener("click", event => {
  const link = event.target.closest("a[href^='#']");
  if (!link || event.defaultPrevented || event.button !== 0 ||
      event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
  showPreview(link.hash);
  openGuide(link.hash);
  if (choices.includes(link)) {
    event.preventDefault();
    if (location.hash !== link.hash) history.pushState(null, "", link.hash);
    const preview = document.querySelector(link.hash);
    if (matchMedia("(max-width: 740px)").matches || preview.getBoundingClientRect().bottom < 100) {
      preview.scrollIntoView();
    }
  }
});
const topicSearch = document.querySelector(".topic-search");
const query = topicSearch.querySelector("input");
const resultCount = topicSearch.querySelector("[role=status]");
const topics = [...document.querySelectorAll(".guide-steps details")];

function filterTopics() {
  const words = query.value.trim().toLowerCase().split(/\s+/);
  let count = 0;
  for (const topic of topics) {
    const content = topic.textContent.toLowerCase();
    topic.hidden = !words.every(word => content.includes(word));
    if (!topic.hidden) count++;
  }
  resultCount.textContent = !count ? "No matches. Try another word." :
    query.value.trim() ? `${count} of ${topics.length} topics` : `${count} topics`;
}

topicSearch.hidden = false;
query.addEventListener("input", filterTopics);
filterTopics();

function openGuide(hash) {
  const target = document.getElementById(hash.slice(1));
  if (!target?.matches(".guide-steps details")) return;
  if (target.hidden) {
    query.value = "";
    filterTopics();
  }
  target.open = true;
}

openGuide(location.hash);
window.addEventListener("hashchange", () => {
  showPreview(location.hash || choices[0].hash);
  openGuide(location.hash);
});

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
  for (const link of document.querySelectorAll(".tour-shot")) {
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
