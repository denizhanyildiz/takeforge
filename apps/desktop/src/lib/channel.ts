/**
 * The channel that is open (TF-00203): the Library shows its videos and new videos are made for it.
 * Its id is remembered in localStorage; the channels themselves are kept by the core.
 */
import type { Channel, JobSummary } from "@/lib/ipc";

const KEY = "takeforge.channel";
const LIBRARY_KEY = "takeforge.library";

/** Id of the open channel; the core takes the first one for null or an id it does not know. */
export const openChannelId = () => localStorage.getItem(KEY);
export const rememberChannel = (id: string) => localStorage.setItem(KEY, id);

/** The channel with this id, else the first. */
export const pickChannel = (channels: Channel[], id: string | null) =>
  channels.find((c) => c.id === id) ?? channels[0];

/** The videos of one channel; those from before there were channels are the first one's. */
export const videosOf = <J extends Pick<JobSummary, "channel">>(jobs: J[], channels: Channel[], channel: Channel | undefined) =>
  channel ? jobs.filter((j) => pickChannel(channels, j.channel)?.id === channel.id) : jobs;

/** Id of the open library of the open channel; null = its first one. */
export const openLibraryId = () => localStorage.getItem(LIBRARY_KEY);
export const rememberLibrary = (id: string | null) =>
  id === null ? localStorage.removeItem(LIBRARY_KEY) : localStorage.setItem(LIBRARY_KEY, id);

/** The library with this id; null, the first one, also for an id the channel does not have. */
export const pickLibrary = (channel: Channel | undefined, id: string | null) =>
  channel?.libraries.find((l) => l.id === id) ?? null;
