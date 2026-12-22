export class DragReorder {
	dragIndex = $state<number | null>(null);
	dropIndex = $state<number | null>(null);

	constructor(private readonly onMove: (from: number, to: number) => void) {}

	start(event: DragEvent, index: number) {
		this.dragIndex = index;
		this.dropIndex = index;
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
		this.dropIndex = index;
	}

	drop(event: DragEvent, index: number) {
		event.preventDefault();
		const from = this.dragIndex;
		this.end();
		if (from === null) return;
		this.onMove(from, index);
	}

	end() {
		this.dragIndex = null;
		this.dropIndex = null;
	}

	rowClass(index: number) {
		return [
			this.dragIndex === index ? 'opacity-50' : '',
			this.dragIndex !== null && this.dropIndex === index && this.dragIndex !== index
				? 'ring-2 ring-primary/60'
				: ''
		]
			.filter(Boolean)
			.join(' ');
	}
}
