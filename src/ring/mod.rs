// Ring Royale, the fourth game of the pack: a wrestling tournament that chat fights by typing RED
// or BLUE. `show` runs it, `rules` decides it, `chat` reads it, `stage` and `arena` draw it, `body`
// and `pose` build the wrestlers, and `sound` is the arena.
mod arena;
mod body;
mod canvas;
mod chat;
mod gpu;
mod pose;
mod rules;
mod show;
mod sound;
mod stage;
mod viewers;

pub use show::Show;
