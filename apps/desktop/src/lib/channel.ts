/**
 * The channel that is open (TF-00203): the Library shows its videos and new videos are made for it.
 * Its id is remembered in localStorage; the channels themselves are kept by the core.
 */
import type { Channel, JobSummary } from "@/lib/ipc";

const KEY = "takeforge.channel";

/** Id of the open channel; the core takes the first one for null or an id it does not know. */
export const openChannelId = () => localStorage.getItem(KEY);
export const rememberChannel = (id: string) => localStorage.setItem(KEY, id);

/** The channel with this id, else the first. */
export const pickChannel = (channels: Channel[], id: string | null) =>
  channels.find((c) => c.id === id) ?? channels[0];

/** The videos of one channel; those from before there were channels are the first one's. */
export const videosOf = (jobs: JobSummary[], channels: Channel[], channel: Channel | undefined) =>
  channel ? jobs.filter((j) => pickChannel(channels, j.channel)?.id === channel.id) : jobs;
