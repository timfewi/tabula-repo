"use strict";
const byId = (id) => document.getElementById(id);
const generated = byId("generated");
const date = new Date(Number(generated.dataset.epoch) * 1000);
if (!Number.isNaN(date.getTime())) {
  generated.dateTime = date.toISOString();
  generated.textContent = "Generated " + date.toLocaleString();
}
const passages = Array.from(document.querySelectorAll("[data-section]"));
const cards = Array.from(document.querySelectorAll("[data-card]"));
const search = byId("search");
const freshness = byId("freshness");
const count = byId("filter-count");
const picks = Array.from(document.querySelectorAll("[data-review-id]"));
const selection = byId("selection");
const action = byId("review-action");
const command = byId("review-command");
const result = byId("review-result");
const live = Boolean(document.body.dataset.snapshot);

function filter() {
  const query = search.value.trim().toLocaleLowerCase();
  const status = freshness.value;
  let visible = 0;
  for (const passage of passages) {
    const match = status === "all" || passage.dataset.freshness === status ||
      (status === "unreviewed" && passage.dataset.freshness !== "removed" && passage.dataset.review !== "acknowledged");
    passage.hidden = !match || !passage.textContent.toLocaleLowerCase().includes(query);
    if (!passage.hidden) visible++;
  }
  for (const card of cards) {
    card.hidden = Boolean(card.querySelector("[data-section]")) && !card.querySelector("[data-section]:not([hidden])");
  }
  count.textContent = `${visible} of ${passages.length} sections`;
  byId("no-results").hidden = visible > 0 || passages.length === 0;
}

const selected = () => picks.filter((pick) => pick.checked).map((pick) => pick.dataset.reviewId);
const selectedLabel = (n) => `${n} ${n === 1 ? "section" : "sections"} selected`;

function showSelection() {
  const ids = selected();
  selection.textContent = selectedLabel(ids.length);
  action.disabled = ids.length === 0;
  command.value = ids.length ? "tabula update . --review " + ids.join(" ") : "";
  result.textContent = "";
  for (const pick of picks) {
    pick.closest(".pick").nextElementSibling.hidden = !pick.checked;
  }
}

async function copyCommand() {
  try {
    await navigator.clipboard.writeText(command.value);
    result.textContent = "Command copied. Run it in the repository to save your review.";
  } catch {
    command.focus();
    command.select();
    result.textContent = "Copy the selected command, then run it in the repository.";
  }
}

search.addEventListener("input", filter);
freshness.addEventListener("change", filter);
byId("filters").hidden = false;
if (picks.length) {
  for (const pick of picks) {
    pick.closest(".pick").hidden = false;
    pick.addEventListener("change", showSelection);
  }
  byId("review-controls").hidden = false;
  byId("offline-controls").hidden = live;
  if (!live) action.addEventListener("click", copyCommand);
  showSelection();
}
filter();
