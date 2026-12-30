# The dictionary

The recognizer writes some names wrong, always in the same way. Aloud corrects them before the agent reads them.

```yaml
pull request:       # what was meant
  - pool request    # what the recognizer writes
  - pool requeste
```

- One file for each subject. Capitals do not matter in what was heard, and only whole words are changed.
- A line here is for everybody: only a mistake heard in a real conversation, and never words that people do mean. "Just fire" is not here, although
  it was heard for "justfile".
- A new file needs its line in `OURS`, in [src/words.rs](../src/words.rs).

Your own names go in `~/.config/aloud/dictionary/`, in files like these, with any name that ends in `.yaml`. They win over the ones here.
Aloud reads them when it opens.

It is YAML, of which only this is read: names, lists with `-` or in `[a, b]`, quotes and comments.
