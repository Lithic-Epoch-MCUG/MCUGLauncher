import type {
  McugAccountInfo,
  McugAccountStateInfo,
  McugFriendEntryInfo,
  McugFriendsSnapshotInfo,
  McugPresenceInfo,
  McugPublicUserInfo,
  McugSearchUserInfo,
  McugSubmissionResult,
  SubmitMcugAnnouncementRequest,
  SubmitMcugQuoteRequest,
  SubmitMcugRecommendationRequest,
  SubmitMcugServerRequest,
} from "@mcugl/plugin-sdk";
import type { SavedInfo } from "../../types/launcher";
import { call } from "../invoke";

export type {
  McugAccountInfo,
  McugAccountStateInfo,
  McugFriendEntryInfo,
  McugFriendsSnapshotInfo,
  McugPresenceInfo,
  McugPublicUserInfo,
  McugSearchUserInfo,
  McugSubmissionResult,
  SubmitMcugAnnouncementRequest,
  SubmitMcugQuoteRequest,
  SubmitMcugRecommendationRequest,
  SubmitMcugServerRequest,
};

export const getMcugAccount = (refresh = false) =>
  call<McugAccountStateInfo>("get_mcug_account", { refresh });

export const startMcugLogin = () => call<McugAccountInfo>("start_mcug_login");

export const exchangeMcugCode = (code: string) =>
  call<McugAccountInfo>("exchange_mcug_code", { code });

export const cancelMcugLogin = () => call<SavedInfo>("cancel_mcug_login");

export const logoutMcugAccount = () => call<SavedInfo>("logout_mcug_account");

export const reportMcugPresence = (
  status: "ONLINE" | "PLAYING" | "OFFLINE",
  serverName?: string,
  gameVersion?: string,
) =>
  call<SavedInfo>("report_mcug_presence", {
    status,
    ...(serverName ? { serverName } : {}),
    ...(gameVersion ? { gameVersion } : {}),
  });

export const updateMcugProfile = (patch: {
  nickname?: string;
  bio?: string;
  qqNumber?: string;
  mcUsername?: string;
}) => call<McugAccountInfo>("update_mcug_profile", patch);

export const uploadMcugAvatar = (dataUrl: string) =>
  call<McugAccountInfo>("upload_mcug_avatar", { dataUrl });

export const listMcugFriends = () =>
  call<McugFriendsSnapshotInfo>("list_mcug_friends");

export const searchMcugUsers = (query: string) =>
  call<McugSearchUserInfo[]>("search_mcug_users", { query });

export const sendMcugFriendRequest = (targetUserId: string) =>
  call<SavedInfo>("send_mcug_friend_request", { targetUserId });

export const actMcugFriend = (
  friendshipId: string,
  action: "accept" | "reject" | "block" | "unblock",
) => call<SavedInfo>("act_mcug_friend", { friendshipId, action });

export const deleteMcugFriend = (friendshipId: string) =>
  call<SavedInfo>("delete_mcug_friend", { friendshipId });

export const submitMcugAnnouncement = (request: SubmitMcugAnnouncementRequest) =>
  call<McugSubmissionResult>("submit_mcug_announcement", { request });

export const submitMcugServer = (request: SubmitMcugServerRequest) =>
  call<McugSubmissionResult>("submit_mcug_server", { request });

export const submitMcugRecommendation = (request: SubmitMcugRecommendationRequest) =>
  call<McugSubmissionResult>("submit_mcug_recommendation", { request });

export const submitMcugQuote = (request: SubmitMcugQuoteRequest) =>
  call<McugSubmissionResult>("submit_mcug_quote", { request });
