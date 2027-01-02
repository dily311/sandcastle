import "$/lib/design/tokens/global.css";
import "$/lib/design/tokens/fixed.css";
import "$/lib/design/tokens/theme.css";
import "$/lib/design/tokens/icons.css";
import { installThemeStyles } from "$/lib/design/themes/load";
import { mount } from "svelte";
import ShimejiWidget from "./ShimejiWidget.svelte";

installThemeStyles();
mount(ShimejiWidget, { target: document.body });
