// @description Shows the crown next to a server's owner in the servers where Discord hides it
// @version 1.0.0
// @author Ritmada (Equicord ForceOwnerCrown port)
// @permissions gateway

// Discord hides its own crown in servers that list an administrator role separately, so those are
// the servers this one is drawn in.
const OWNER = `
  SELECT json_extract(CAST(v AS TEXT), '$.properties.owner_id') AS owner,
    EXISTS (
      SELECT 1 FROM json_each(CAST(v AS TEXT), '$.roles')
      WHERE json_extract(value, '$.hoist')
        AND CAST(json_extract(value, '$.permissions') AS INTEGER) & 8
    ) AS hidden
  FROM guilds WHERE k = ?`;

const CROWN = {
  svg: '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" d="M2.5 7.2 7 11l5-7 5 7 4.500-3.800L19.700 17H4.300L2.500 7.200ZM4.500 18.500h15V20a1 1 0 0 1-1 1h-13a1 1 0 0 1-1-1v-1.500Z"/></svg>',
  color: 0xfff0b232,
};

let guild = null;
let owner = null;
let stopped = false;

const crowns = phoenix.ui.addMemberDecoration({
  render: ({ userId }) => (userId === owner ? { icons: [CROWN] } : null),
});

async function ownerOf(id) {
  if (!id) return null;
  const [row] = await phoenix.stores.sql(OWNER, id.padStart(20, "0"));
  return row?.hidden ? String(row.owner) : null;
}

// A decoration is drawn once per user and kept, so only the owners of the server left and the one
// opened are drawn again.
async function follow() {
  while (!stopped) {
    const open = phoenix.here().guildId;
    if (open !== guild) {
      try {
        const next = await ownerOf(open);
        const last = owner;
        guild = open;
        owner = next;
        for (const user of new Set([last, next])) if (user) crowns.update(user);
      } catch (err) {
        guild = open;
        phoenix.log.warn(`force-owner-crown: ${err}`);
      }
    }
    await phoenix.sleep(500);
  }
}

phoenix.onUnload(() => {
  stopped = true;
});
follow();
