import "./graphics";
import buttonCss from "./Button.css?inline";
import cardCss from "./UiKit.module.css?inline";
import messageCss from "./Message.css?inline";

const sheet = new CSSStyleSheet();
sheet.replaceSync(buttonCss + "\n" + cardCss);

function shadow(host: HTMLElement, delegatesFocus = false) {
  const root = host.attachShadow({ mode: "open", delegatesFocus });
  root.adoptedStyleSheets = [sheet];
  return root;
}

const messageSheet = new CSSStyleSheet();
messageSheet.replaceSync(messageCss);

class GoodwinStatus extends HTMLElement {
  static observedAttributes = ["tone"];
  connectedCallback() {
    this.classList.add("gw-status");
  }

  attributeChangedCallback() {
    this.dataset.tone = this.getAttribute("tone") ?? "neutral";
  }
}

function styledElement(className: string) {
  return class extends HTMLElement {
    connectedCallback() {
      this.classList.add(className);
    }
  };
}

class GoodwinMessage extends HTMLElement {
  constructor() {
    super();
    const root = this.attachShadow({ mode: "open" });
    root.adoptedStyleSheets = [messageSheet];
    root.innerHTML = '<article><header><slot name="author"></slot></header><div class="body"><slot></slot></div><slot name="feedback"></slot></article>';
  }
}

class GoodwinButton extends HTMLElement {
  static formAssociated = true;
  static observedAttributes = ["disabled", "busy", "variant", "aria-label"];
  #internals = this.attachInternals();
  #button = document.createElement("button");
  #fieldsetDisabled = false;

  constructor() {
    super();
    this.#button.type = "button";
    this.#button.className = "gw-button";
    this.#button.append(document.createElement("slot"));
    shadow(this, true).append(this.#button);
    this.addEventListener("click", event => {
      if (this.#button.disabled) {
        event.preventDefault();
        event.stopImmediatePropagation();
        return;
      }
      const form = this.#internals.form;
      if (!form) return;
      // Allow listeners on the host or form to cancel the default action.
      setTimeout(() => {
        if (event.defaultPrevented || this.#button.disabled || form !== this.#internals.form) return;
        if (this.getAttribute("type") === "reset") form.reset();
        if (this.getAttribute("type") !== "submit") return;
        const submitter = document.createElement("button");
        submitter.type = "submit";
        submitter.hidden = true;
        submitter.name = this.getAttribute("name") ?? "";
        submitter.value = this.getAttribute("value") ?? "";
        form.append(submitter);
        try { form.requestSubmit(submitter); } finally { submitter.remove(); }
      });
    });
  }

  formDisabledCallback(disabled: boolean) {
    this.#fieldsetDisabled = disabled;
    this.attributeChangedCallback();
  }

  attributeChangedCallback() {
    this.#button.disabled = this.#fieldsetDisabled || this.hasAttribute("disabled") || this.hasAttribute("busy");
    this.#button.setAttribute("aria-busy", String(this.hasAttribute("busy")));
    const label = this.getAttribute("aria-label");
    if (label) this.#button.setAttribute("aria-label", label);
    else this.#button.removeAttribute("aria-label");
    this.#button.dataset.variant = this.getAttribute("variant") ?? "secondary";
  }
}

class GoodwinCard extends HTMLElement {
  constructor() {
    super();
    const section = document.createElement("section");
    section.append(document.createElement("slot"));
    shadow(this).append(section);
  }
}

customElements.define("gw-button", GoodwinButton);
customElements.define("gw-card", GoodwinCard);
customElements.define("gw-switch", styledElement("gw-switch-control"));
customElements.define("gw-text", styledElement("gw-text"));
customElements.define("gw-surface", styledElement("gw-surface"));
customElements.define("gw-record-cover", styledElement("gw-record-cover"));
customElements.define("gw-divider", class extends HTMLElement {
  connectedCallback() { this.setAttribute("role", "separator"); }
});
customElements.define("gw-slider", styledElement("gw-slider"));
customElements.define("gw-indicator", styledElement("gw-indicator"));
customElements.define("gw-caret", styledElement("gw-caret"));
customElements.define("gw-sheet-handle", styledElement("gw-sheet-handle"));
customElements.define("gw-scrim", styledElement("gw-scrim"));
class GoodwinAmplitude extends styledElement("gw-amplitude") {
  constructor() {
    super();
    const slot = document.createElement("slot");
    const root = this.attachShadow({ mode: "open" });
    const style = document.createElement("style");
    style.textContent = "slot { display: contents } span { width: 3px; border-radius: 2px; background: currentColor }";
    for (const height of [20, 42, 68, 46, 89, 100, 60, 84, 48, 28]) {
      const bar = document.createElement("span");
      bar.style.height = height + "%";
      slot.append(bar);
    }
    root.append(style, slot);
  }
}
customElements.define("gw-amplitude", GoodwinAmplitude);
customElements.define("gw-save-actions", styledElement("gw-save-actions"));
customElements.define("gw-nav-marker", styledElement("gw-nav-marker"));
customElements.define("gw-track", styledElement("gw-track"));
customElements.define("gw-fill", styledElement("gw-fill"));
customElements.define("gw-thumb", styledElement("gw-thumb"));
customElements.define("gw-disclosure", styledElement("gw-native-disclosure"));
customElements.define("gw-field", styledElement("gw-field"));
customElements.define("gw-status", GoodwinStatus);
customElements.define("gw-inline-error", styledElement("gw-inline-error"));
customElements.define("gw-empty-state", styledElement("gw-empty-state"));
customElements.define("gw-message", GoodwinMessage);
