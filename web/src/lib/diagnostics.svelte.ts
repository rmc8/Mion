import { normalizeDiagnosticError, type DiagnosticErrorEntry } from './diagnostics-format';

const MAX_ERRORS = 12;

let errors = $state<DiagnosticErrorEntry[]>([]);

export function recordDiagnosticError(entry: Omit<DiagnosticErrorEntry, 'at'> & { at?: string }): void {
	const next = normalizeDiagnosticError(entry);
	errors = [...errors, next].slice(-MAX_ERRORS);
}

export function getDiagnosticErrors(): DiagnosticErrorEntry[] {
	return errors;
}

export function clearDiagnosticErrors(): void {
	errors = [];
}
