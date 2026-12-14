// A question before something that cannot simply be taken back.

export interface Sure {
  /** What the button that does it says: `Delete`. */
  action?: string;
  /** Something is lost by it. */
  danger?: boolean;
}
/** What closing the window would lose. */
export interface Leaving {
  unsaved: string[];
  /** Work in progress; nothing goes on without the window. */
  working: string[];
}
export interface Doubt extends Required<Sure> {
  /** The question, and what there is to know before answering. */
  question: string;
  about: string;
  answer: (yes: boolean) => void;
}

class Confirming {
  now = $state.raw<Doubt | null>(null);

  ask(message: string, { action = 'Continue', danger = false }: Sure = {}): Promise<boolean> {
    this.now?.answer(false);
    // `Delete it? This cannot be undone.`: what is asked, then what it means.
    const end = message.indexOf('? ');
    const [question, about] = end < 0 ? [message, ''] : [message.slice(0, end + 1), message.slice(end + 2)];
    return new Promise((resolve) => {
      this.now = {
        question,
        about,
        action,
        danger,
        answer: (yes) => {
          this.now = null;
          resolve(yes);
        },
      };
    });
  }
}
export const confirming = new Confirming();
