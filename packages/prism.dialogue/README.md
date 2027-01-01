# Dialogue

Conversations as text files: topics with conditions, lines, choices, and facts that are remembered. A runtime package: the Gobo
module `dialogue`. It says what is said and by whom; the game draws it.

```sh
prism pkg install prism.dialogue --yes
```

## The file

`assets/talk/village.talk`:

```
// The first entry of a topic whose conditions hold is the one that is said: put the particular ones first.
== miller | day>=2, saw_fire, once
Miller: You saw it too.
* I did. -> miller_truth
* [brave] It was me.
* Saw what?
Miller: Never mind.

== miller
Miller: Morning.
[!paid] Miller: You still owe me.

== miller_truth
- set trusted
- tell door_opens
Miller: Then come in.
```

| Written | Means |
|---|---|
| `== topic \| a, !b, day>=2, once` | An entry, and when it is said. `once`: never again |
| `Name: words` | A line |
| `[conditions]` before a line, a choice or an action | Only then |
| `* words -> topic` | A choice, shown with the line before it. Without `->` it goes on below the choices |
| `- set fact 3`, `- add fact 1` | Facts are whole numbers; one that nobody set is 0. The number can be left out: 1. It can be another fact: `- add money cargo`, `- add money -price` |
| `{fact}` in a line or a choice | The number of that fact, as it is when it is said |
| `- tell word` | Tells the game, which asks `dialogue::told()` |
| `- go topic`, `- end` | |

An unknown topic, a bad condition or a line without a name stops the file from loading, with the number of the line in the log. The
file reloads while the game runs, when the game watches its assets.

## The script

```gobo
use dialogue

dialogue::open("talk/village.talk")
dialogue::restore(save::get_string("facts", ""))

if dialogue::can("miller") { /* show the prompt */ }
dialogue::start("miller")
dialogue::who()  dialogue::text()  dialogue::choices()     // draw these while dialogue::active()
dialogue::next()                                           // the line was read
dialogue::choose(0)                                        // the first answer

dialogue::set_fact("day", 2)
save::set_string("facts", dialogue::saved())
```
