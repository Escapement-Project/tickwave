# escapement-tickwave-words

The texts of tickwave's viewers, in the reader's language. A text stands in the code in English:

```rust
ui.label(tr!("Memory for decoded items"));
tr!("Couldn't load {file}: {why}", file = filename(&path), why);
tr_n!(notes, "{n} note", "{n} notes", n = grouped(notes));
```

The page has the same in `web/src/tr.ts`: `tr("Memory for decoded items")`, and `trN` for a text that counts. Markup that
stands whole in a file needs no call. `trMarkup` reads its words and its `title`, `aria-label` and `placeholder`.

There is no language beside English yet.

## A language

A language is one JSON file for both viewers. It has its words under each text's English:

```json
{
  "language": "ru",
  "texts": {
    "Memory for decoded items": "Память для декодированного",
    "{n} notes": {"one": "{n} заметка", "few": "{n} заметки", "many": "{n} заметок"},
    "a level|Low": "Низкий"
  }
}
```

- The parts in braces are filled in as the program runs. Put them in any order.
- A text that counts has a form for each of the language's plurals, by [CLDR's names](https://www.unicode.org/cldr/charts/latest/supplemental/language_plural_rules.html).
- A text before a `|` says in which sense its English is meant.
- A text that isn't there shows in English.

`.github/scripts/words.py list` writes such a file with every text and no words. To see it in the app, start it with
`TICKWAVE_LANGUAGE=ru.json tickwave-viewer`.

## Adding a text

- Say a whole sentence, not pieces that the code joins: another language orders them otherwise.
- Give the same text the same names of its parts in both viewers. `words.py list` says where they differ.
- Where one English word has two senses, such as "Open" on a button and "open" for a file that is, use `tr_in!("a file's state",
  "open")`.
- A figure in a sentence may have a look of its own, such as bold. `either_side(tr_parts!("the first {n} of {all}"), "n", …)`
  gives what stands before it and after it, on the page `eitherSide(trParts(…), …)`. Either can be empty.
- What goes into a file, a link or a citation stays English, and so do the decoders' labels. Where the same code words
  the screen, write the file inside `in_english(|| …)`, on the page `inEnglish(() => …)`.
- `words.py marked` writes a language that puts ⟦brackets⟧ around every text. What a viewer then shows without them isn't
  said through `tr!`.
