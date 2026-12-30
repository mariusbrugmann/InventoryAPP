import { signal } from "@preact/signals";

export interface Page<T> {
  rows: T[];
  total: number;
}

/** A long list that loads the parts someone looks at. */
export class PagedList<T extends { id: string }, P extends Page<T> = Page<T>> {
  readonly total = signal<number | null>(null);
  readonly error = signal<unknown>(null);
  /** Changes whenever rows do; read it to re-render. */
  readonly version = signal(0);
  /** Changes when the list starts over from its first row. */
  readonly starts = signal(0);

  private pages = new Map<number, T[]>();
  private loading = new Set<number>();
  private generation = 0;
  private from = 0;
  private to = 0;

  constructor(
    private readonly load: (offset: number, limit: number) => Promise<P>,
    private readonly size = 100,
    /** Called with answers that are used, not with those a newer request has overtaken. */
    private readonly accepted: (page: P) => void = () => {},
  ) {}

  at(i: number): T | undefined {
    return this.pages.get(Math.floor(i / this.size))?.[i % this.size];
  }

  indexOf(id: string): number {
    for (const [p, rows] of this.pages) {
      const i = rows.findIndex((r) => r.id === id);
      if (i >= 0) return p * this.size + i;
    }
    return -1;
  }

  /** Tell the list which rows are on screen. */
  show(from: number, to: number): void {
    this.from = from;
    this.to = to;
    if (this.total.peek() === null) return;
    for (const p of this.visiblePages()) if (!this.pages.has(p) && !this.loading.has(p)) void this.fetchPage(p);
  }

  /** Fetches again. What is on screen stays until the answer is here. */
  async reload(fromTop = false): Promise<void> {
    const gen = ++this.generation;
    if (fromTop) {
      this.to -= this.from;
      this.from = 0;
    }
    this.loading.clear();
    const wanted = this.visiblePages();
    try {
      const got = await Promise.all(wanted.map(async (p) => [p, await this.load(p * this.size, this.size)] as const));
      if (gen !== this.generation) return;
      this.pages = new Map(got.map(([p, page]) => [p, page.rows]));
      this.total.value = got[0]?.[1].total ?? 0;
      this.error.value = null;
      for (const [, page] of got) this.accepted(page);
      this.version.value++;
      if (fromTop) this.starts.value++;
      this.show(this.from, this.to);
    } catch (e) {
      if (gen === this.generation) this.error.value = e;
    }
  }

  replace(row: T): void {
    for (const rows of this.pages.values()) {
      const i = rows.findIndex((r) => r.id === row.id);
      if (i >= 0) {
        rows[i] = row;
        this.version.value++;
        return;
      }
    }
  }

  private visiblePages(): number[] {
    const first = Math.floor(this.from / this.size);
    const last = Math.floor(Math.max(this.from, this.to) / this.size);
    return Array.from({ length: last - first + 1 }, (_, i) => first + i);
  }

  private async fetchPage(p: number): Promise<void> {
    const gen = this.generation;
    this.loading.add(p);
    try {
      const page = await this.load(p * this.size, this.size);
      if (gen !== this.generation) return;
      this.pages.set(p, page.rows);
      this.total.value = page.total;
      this.error.value = null;
      this.accepted(page);
      this.version.value++;
    } catch (e) {
      if (gen === this.generation) this.error.value = e;
    } finally {
      if (gen === this.generation) this.loading.delete(p);
    }
  }
}
