import { db } from "../../lib/supabase";
import {
  cancelledPersonalSeriesCount,
  personalSeriesReceipt,
} from "./personal-series-schema";
import type { PersonalSeriesPayload } from "../../../frontend/shared/calendar/personal-series";
export {
  preparePersonalSeries,
  type PersonalSeriesPayload,
} from "../../../frontend/shared/calendar/personal-series";

export async function savePersonalSeries(
  requestId: string,
  payload: PersonalSeriesPayload,
) {
  const { data, error } = await db().rpc("create_my_personal_event_series", {
    p_request_id: requestId,
    ...payload,
  });
  if (error) throw error;
  const receipt = personalSeriesReceipt.parse(data);
  if (receipt.created !== payload.p_occurrences.length)
    throw new Error("Unconfirmed personal calendar series");
  return receipt;
}

export async function cancelFuturePersonalEvents(seriesId: string) {
  const { data, error } = await db().rpc("cancel_my_future_personal_events", {
    p_series_id: seriesId,
  });
  if (error) throw error;
  return cancelledPersonalSeriesCount.parse(data);
}
