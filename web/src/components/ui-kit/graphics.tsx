import { render } from "@solidjs/web";
import { Icon, isIconName } from "../icons";
import logo from "../../assets/goodwin.svg";
import playbackCss from "./PlaybackIcon.css?inline";

class GoodwinIcon extends HTMLElement {
  static observedAttributes = ["name", "size"];
  #dispose?: () => void;

  connectedCallback() {
    this.#draw();
  }

  attributeChangedCallback() {
    if (this.isConnected) this.#draw();
  }

  disconnectedCallback() {
    this.#dispose?.();
    this.#dispose = undefined;
  }

  #draw() {
    this.#dispose?.();
    const name = this.getAttribute("name") ?? "";
    if (!isIconName(name)) return;
    const size = Number(this.getAttribute("size"));
    const target = this.shadowRoot ?? this.attachShadow({ mode: "open" });
    this.#dispose = render(() => <Icon name={name} size={size > 0 ? size : 20} />, target);
  }
}

class GoodwinMark extends HTMLElement {
  constructor() {
    super();
    const img = document.createElement("img");
    img.alt = "";
    img.src = logo;
    img.style.cssText = "width:100%;height:auto;display:block";
    this.attachShadow({ mode: "open" }).append(img);
  }
}

customElements.define("gw-icon", GoodwinIcon);
customElements.define("gw-mark", GoodwinMark);

const playbackSheet = new CSSStyleSheet();
playbackSheet.replaceSync(playbackCss);
customElements.define("gw-playback-icon", class extends HTMLElement {
  constructor() {
    super();
    const root = this.attachShadow({ mode: "open" });
    root.adoptedStyleSheets = [playbackSheet];
    root.append(document.createElement("i"));
  }
});
