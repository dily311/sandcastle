import { getContext, setContext, type Snippet } from "svelte";

const KEY = Symbol();
/** What stands beside every line that is said, in the text below. */
export const besideLines = (face: () => Snippet | null) => setContext(KEY, face);
export const faceOfLines = () => getContext<(() => Snippet | null) | undefined>(KEY);
