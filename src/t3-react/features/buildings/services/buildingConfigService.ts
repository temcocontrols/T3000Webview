/**
 * Building configuration list - read only.
 *
 * The buildings of a T3000 installation live in the master database (T3000.db) and in the
 * Database\Buildings\<name> folders, both owned by the desktop app: a building is added,
 * changed or deleted in the desktop "Building Configration" page (Alt+B), never from the web.
 * So this page reads the rows that page reads through `GET /api/t3_device/buildings`
 * (read-only on T3000.db).
 */

import { API_BASE_URL } from '@t3-react/config/constants';

/** One row of the desktop Building Configration list, as the T3000 Building table holds it. */
export interface BuildingConfigRow {
	/** 1-based position, the "Item" column. */
	item: number;
	/** Building (Main_BuildingName): the name the master database keys a building by. */
	name: string;
	buildingName: string;
	protocol: string;
	ipAddress: string;
	ipPort: string;
	comPort: string;
	baudRate: string;
	buildingPath: string;
	/** True for the building T3000 starts in (Default_SubBuilding = 1). */
	isDefault: boolean;
}

function text(value: unknown): string {
	return value === undefined || value === null ? '' : String(value);
}

/** The buildings T3000 lists in its Building Configration page. */
export async function readBuildings(): Promise<BuildingConfigRow[]> {
	const response = await fetch(`${API_BASE_URL}/api/t3_device/buildings`);
	if (!response.ok) {
		let message = `The building list could not be read (${response.status} ${response.statusText})`;
		try {
			const body = await response.json();
			if (typeof body?.error === 'string' && body.error !== '') {
				message = body.error;
			}
		} catch {
			// the status code says enough
		}
		throw new Error(message);
	}
	const json = await response.json();
	const rows = Array.isArray(json?.buildings) ? json.buildings : [];
	return rows.map((entry: unknown, index: number) => {
		const row = (entry ?? {}) as Record<string, unknown>;
		return {
			item: Number(row.item ?? index + 1),
			name: text(row.name),
			buildingName: text(row.buildingName),
			protocol: text(row.protocol),
			ipAddress: text(row.ipAddress),
			ipPort: text(row.ipPort),
			comPort: text(row.comPort),
			baudRate: text(row.baudRate),
			buildingPath: text(row.buildingPath),
			isDefault: row.isDefault === true || row.isDefault === 1,
		};
	});
}
