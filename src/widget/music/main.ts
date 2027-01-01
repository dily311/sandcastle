import "$/lib/design/tokens/index.css";
import "$/styles/base.css";
import { mount } from "svelte";
import MusicWidget from "./MusicWidget.svelte";
document.body.classList.add("sc-app");
mount(MusicWidget, { target: document.body });
