/** Micro-USD as dollars. Small amounts keep enough digits to be more than zero. */
export function dollars(micro: string | number, language: string): string {
	const value = Number(micro) / 1e6;
	const digits = value === 0 || value >= 1 ? 2 : Math.min(6, Math.max(2, 1 - Math.floor(Math.log10(value))));
	return value.toLocaleString(language, { style: "currency", currency: "USD", currencyDisplay: "narrowSymbol", minimumFractionDigits: 2, maximumFractionDigits: digits });
}
/** Dollars as typed, to micro-USD. `undefined` when it is not an amount. */
export function microOf(text: string): number | undefined {
	const clean = text.trim().replace(/^\$/, "").replace(",", ".");
	if (!/^\d+(\.\d+)?$/.test(clean)) return undefined;
	return Math.round(Number(clean) * 1e6);
}
