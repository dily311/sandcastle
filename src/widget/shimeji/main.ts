import "$/lib/design/tokens/global.css";
import "$/lib/design/tokens/fixed.css";
import "$/lib/design/tokens/theme.css";
import { mount } from "svelte";
import ShimejiWidget from "./ShimejiWidget.svelte";

mount(ShimejiWidget, { target: document.body });
