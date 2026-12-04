// Built-in sample passages for F1, before EPUB import exists (F3).
// All are public domain works (Project Gutenberg). Punctuation is already
// ASCII, as the normalizer will produce it (curly quotes and dashes replaced).

export interface Passage {
  source: string;
  text: string;
}

export const SAMPLE_PASSAGES: Passage[] = [
  {
    source: "Jane Austen, Pride and Prejudice (1813)",
    text:
      "It is a truth universally acknowledged, that a single man in possession of a good fortune, " +
      "must be in want of a wife. However little known the feelings or views of such a man may be " +
      "on his first entering a neighbourhood, this truth is so well fixed in the minds of the " +
      "surrounding families, that he is considered the rightful property of some one or other of " +
      "their daughters.",
  },
  {
    source: "Lewis Carroll, Alice's Adventures in Wonderland (1865)",
    text:
      "Alice was beginning to get very tired of sitting by her sister on the bank, and of having " +
      "nothing to do: once or twice she had peeped into the book her sister was reading, but it " +
      "had no pictures or conversations in it, 'and what is the use of a book,' thought Alice " +
      "'without pictures or conversations?'",
  },
  {
    source: "Herman Melville, Moby-Dick (1851)",
    text:
      "Call me Ishmael. Some years ago - never mind how long precisely - having little or no money " +
      "in my purse, and nothing particular to interest me on shore, I thought I would sail about a " +
      "little and see the watery part of the world.",
  },
  {
    source: "Arthur Conan Doyle, A Scandal in Bohemia (1891)",
    text:
      "To Sherlock Holmes she is always the woman. I have seldom heard him mention her under any " +
      "other name. In his eyes she eclipses and predominates the whole of her sex.",
  },
  {
    source: "Charles Dickens, A Tale of Two Cities (1859)",
    text:
      "It was the best of times, it was the worst of times, it was the age of wisdom, it was the " +
      "age of foolishness, it was the epoch of belief, it was the epoch of incredulity, it was the " +
      "season of Light, it was the season of Darkness, it was the spring of hope, it was the " +
      "winter of despair.",
  },
];
