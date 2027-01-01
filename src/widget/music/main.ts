import { installThemeStyles } from "$/lib/design/themes/load";
import { mount } from "svelte";
import MusicWidget from "./MusicWidget.svelte";
installThemeStyles();
document.body.classList.add("sc-app");
mount(MusicWidget, { target: document.body });
