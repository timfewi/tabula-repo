const dialog = byId("review-dialog");
const save = byId("save-review");
const cancel = byId("cancel-review");
const dialogError = byId("dialog-error");
let saving = false;

action.addEventListener("click", () => {
  byId("dialog-count").textContent = selectedLabel(selected().length);
  dialogError.hidden = true;
  dialog.showModal();
});
cancel.addEventListener("click", () => dialog.close());
dialog.addEventListener("cancel", (event) => {
  if (saving) event.preventDefault();
});

save.addEventListener("click", async () => {
  const ids = selected();
  saving = true;
  save.disabled = true;
  cancel.disabled = true;
  dialogError.hidden = true;
  save.textContent = "Saving…";
  try {
    const response = await fetch("review", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ snapshot: document.body.dataset.snapshot, ids }),
    });
    if (!response.ok) {
      const feedback = await response.json();
      dialogError.textContent = feedback.message || "The review could not be saved.";
      dialogError.hidden = false;
      return;
    }
    sessionStorage.setItem("tabula-confirmed", String(ids.length));
    history.replaceState(null, "", "#review");
    window.location.reload();
  } catch {
    dialogError.textContent = "Could not reach the review session. Reload the board to check whether the review was saved.";
    dialogError.hidden = false;
  } finally {
    saving = false;
    save.disabled = false;
    cancel.disabled = false;
    save.textContent = "Confirm and update";
  }
});

const confirmation = sessionStorage.getItem("tabula-confirmed");
sessionStorage.removeItem("tabula-confirmed");
if (/^[1-9][0-9]{0,2}$/.test(confirmation ?? "")) {
  result.textContent = `${confirmation} ${confirmation === "1" ? "section" : "sections"} confirmed. Baseline updated.`;
  byId("review-heading").focus();
}
