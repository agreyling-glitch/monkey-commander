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
    if (matchMedia("(max-width: 740px)").matches) document.querySelector(link.hash).scrollIntoView();
  }
});
function openGuide(hash) {
  const target = document.getElementById(hash.slice(1));
  if (target?.matches(".guide-steps details")) target.open = true;
}

openGuide(location.hash);
window.addEventListener("hashchange", () => {
  showPreview(location.hash || choices[0].hash);
  openGuide(location.hash);
});

const demo = document.querySelector(".firmware-demo");
const modes = demo.querySelector('[role="group"]');
modes.hidden = false;
const buttons = [...modes.querySelectorAll("button")];
for (const button of buttons) {
  button.addEventListener("click", () => {
    demo.classList.toggle("modern", button === buttons[1]);
    for (const option of buttons) option.setAttribute("aria-pressed", String(option === button));
  });
}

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
