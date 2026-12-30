# Find and follow YouTube channels as Podcasts, through yt-dlp

Many Japanese podcasts are only on YouTube, and Apple's directory cannot find them. So the Podcast screen also searches YouTube, and a YouTube channel can be opened and followed like a feed. yt-dlp, which the app already runs (ADR 0009), reads YouTube's search page and a channel's videos. New Episodes come from the channel's own Atom feed, which lists its 15 newest videos.

An Episode from a channel becomes an ordinary YouTube Source: it plays in the embedded player and its audio is not kept (ADR 0008). Only Episodes from a feed have their audio kept (ADR 0021). The learner accepts that these need a network to study.

## Considered

- The official YouTube Data API: needs a key, and a key inside a desktop app is public and shares one daily quota among all learners.
- Keep the audio as for feeds, for study offline: against ADR 0008, and the picture would be lost.
- Merge a channel with the feed of the same name: a wrong match is worse than two results.

## Consequences

- One search asks both Apple and YouTube, and what the learner types goes to both. Each answers, or fails, on its own.
- YouTube limits some learners' networks (429). Followed channels are therefore checked at the start and every 6 hours, not every hour like feeds.
- Search and channel lists break when YouTube changes, like captions do, and are fixed by updating yt-dlp.
