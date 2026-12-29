# Keep the audio of a podcast Episode that is studied

When the learner studies an Episode, its audio is downloaded to the app's data folder and stays until they delete the Source. This differs from YouTube audio, which is deleted once captions are made (ADR 0008). A podcast feed publishes its files for downloading, and there is no embedded player to play them otherwise. Captions, Loop, Shadowing and hearing an Example again in review all need the file, also without a network.

## Considered

- Stream it: nothing kept on disk, but no study offline, and an Example is lost when the Podcast takes the Episode down. Hosts also insert different ads in each download, so Lines made from one copy need not fit another.
- Keep it in the cache: Lines depend on this exact copy, so clearing the cache would do more than cost a download.
- Take captions from the same Episode on YouTube, as Kumo does: YouTube limits some learners' networks, and a wrong match puts every Line at the wrong time. A feed's own timed Japanese transcript is used, else the captions are made on this computer.

## Consequences

- Studied Episodes take disk space, roughly 1 MB a minute for a common 128 kbit/s file.
- A backup carries the Podcasts and the Sources, not the audio. Audio that is missing is downloaded again when the learner asks, and may then need another Offset or new captions.
