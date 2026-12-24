import type { Shown } from "$/ui/viewing.svelte";

interface Wish {
	/** The picture in use. */
	current: string | null;
	/** Several files may be uploaded at once. */
	many: boolean;
	/** Takes uploaded files as they are, for places that need their names or unpack archives. */
	files: { accept: string; take: (files: File[]) => void } | null;
	answer: (pictures: Shown[]) => void;
}
let wish = $state.raw<Wish | null>(null);
/** The picture picker that is open, if one is. */
export const choosing = () => wish;
export function choosePictures({ current = null, many = false, files = null }: Partial<Omit<Wish, "answer">> = {}): Promise<Shown[]> {
	wish?.answer([]);
	return new Promise(done => {
		wish = {
			current,
			many,
			files,
			answer: pictures => {
				wish = null;
				done(pictures);
			},
		};
	});
}
/** One picture, by hash. Null when the person turned away. */
export const choosePicture = async (current: string | null = null): Promise<string | null> => (await choosePictures({ current }))[0]?.sha256 ?? null;
