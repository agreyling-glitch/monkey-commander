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
  if (choices.includes(link)) {
    event.preventDefault();
    if (location.hash !== link.hash) history.pushState(null, "", link.hash);
    if (matchMedia("(max-width: 740px)").matches) document.querySelector(link.hash).scrollIntoView();
  }
});
window.addEventListener("hashchange", () => {
  showPreview(choices.some(choice => choice.hash === location.hash) ? location.hash : choices[0].hash);
});
