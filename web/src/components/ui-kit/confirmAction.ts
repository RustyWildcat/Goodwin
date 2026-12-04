import { onCleanup } from "solid-js";

/** A modal owned by the current page. Leaving the page cancels the pending action. */
export function createActionConfirmation() {
  let dismiss: (() => void) | undefined;
  onCleanup(() => dismiss?.());

  return function confirmAction(question: string, confirm: string, cancel: string, detail?: string): Promise<boolean> {
    if (dismiss) return Promise.resolve(false);
    const dialog = document.createElement("dialog");
    const title = document.createElement("h2");
    const actions = document.createElement("div");
    const back = document.createElement("button");
    const proceed = document.createElement("button");
    dialog.className = "gw-confirm-dialog";
    dialog.setAttribute("aria-label", question);
    title.textContent = question;
    actions.className = "gw-confirm-actions";
    for (const button of [back, proceed]) {
      button.type = "button";
      button.className = "gw-button";
      actions.append(button);
    }
    back.autofocus = true;
    back.textContent = cancel;
    proceed.dataset.variant = "danger";
    proceed.textContent = confirm;
    dialog.append(title);
    if (detail) {
      const description = document.createElement("p");
      description.id = "gw-confirm-detail";
      description.textContent = detail;
      dialog.setAttribute("aria-describedby", description.id);
      dialog.append(description);
    }
    dialog.append(actions);
    document.body.append(dialog);
    return new Promise(resolve => {
      function finish(accepted: boolean) {
        if (!dialog.isConnected) return;
        dialog.close();
        dialog.remove();
        dismiss = undefined;
        resolve(accepted);
      }
      dismiss = () => finish(false);
      back.onclick = dismiss;
      proceed.onclick = () => finish(true);
      dialog.oncancel = event => { event.preventDefault(); finish(false); };
      dialog.onclose = () => finish(false);
      dialog.showModal();
    });
  };
}
