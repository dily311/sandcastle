export interface Line {
  id: string;
  channel: string;
  hour?: number | null;
  author: string;
  text: string;
  day: number;
  place: string;
  pinned: boolean;
}
