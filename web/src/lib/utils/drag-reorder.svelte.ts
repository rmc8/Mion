import { dropGapForPointer, targetIndexForGap } from './drag-reorder-logic';

export class DragReorder {
	dragIndex = $state<number | null>(null);
	/** Insertion gap in the original list: 0 before the first row, length after the last. */
	dropIndex = $state<number | null>(null);

	constructor(private readonly onMove: (from: number, to: number) => void) {}

	start(event: DragEvent, index: number) {
		this.dragIndex = index;
		this.dropIndex = null;
		if (!event.dataTransfer) return;
		event.dataTransfer.effectAllowed = 'move';
		event.dataTransfer.setData('text/plain', String(index));
		if (event.currentTarget instanceof HTMLElement) {
			event.dataTransfer.setDragImage(event.currentTarget, 24, 24);
		}
	}

	over(event: DragEvent, index: number) {
		if (this.dragIndex === null) return;
		event.preventDefault();
		if (event.dataTransfer) event.dataTransfer.dropEffect = 'move';
		this.dropIndex = this.gapFor(event, index);
	}

	drop(event: DragEvent, index: number) {
		event.preventDefault();
		const from = this.dragIndex;
		const gap = this.dropIndex ?? this.gapFor(event, index);
		this.end();
		if (from === null) return;
		const target = targetIndexForGap(from, gap);
		if (target !== null) this.onMove(from, target);
	}

	end() {
		this.dragIndex = null;
		this.dropIndex = null;
	}

	rowClass(index: number) {
		return this.dragIndex === index ? 'opacity-50' : '';
	}

	/** True when the insertion line should be drawn at `gap` (0..length). */
	isDropGap(gap: number) {
		if (this.dragIndex === null || this.dropIndex === null) return false;
		return this.dropIndex === gap && targetIndexForGap(this.dragIndex, gap) !== null;
	}

	private gapFor(event: DragEvent, index: number) {
		const target = event.currentTarget;
		if (target instanceof HTMLElement) {
			const rect = target.getBoundingClientRect();
			return dropGapForPointer(event.clientY, rect.top, rect.height, index);
		}
		return index;
	}
}
