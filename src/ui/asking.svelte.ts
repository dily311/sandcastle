/** Questions asked from code, one after another. `null` means the person turned away. */
export interface Question {
	kind: "text" | "confirm" | "choose";
	title: string;
	body?: string;
	value?: string;
	placeholder?: string;
	yes?: string;
	/** Without it a confirmation has one button. */
	no?: string;
	choices?: string[];
	multiple?: boolean;
	answer: (value: string | null) => void;
}
export const questions = $state<Question[]>([]);
export function ask(question: Omit<Question, "answer">): Promise<string | null> {
	return new Promise(done => {
		questions.push({
			...question,
			answer: value => {
				questions.shift();
				done(value);
			},
		});
	});
}
