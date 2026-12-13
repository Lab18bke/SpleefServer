export interface BlockFaces {
  top: string;
  side: string;
  front: string;
}

const BLOCKS: Record<string, BlockFaces> = {
  vanilla: { top: "block/grass_block_top.png", side: "block/grass_block_side.png", front: "block/grass_block_side.png" },
  paper: { top: "block/birch_planks.png", side: "block/bookshelf.png", front: "block/bookshelf.png" },
  purpur: { top: "block/purpur_pillar.png", side: "block/purpur_block.png", front: "block/purpur_block.png" },
  folia: { top: "block/flowering_azalea_leaves.png", side: "block/azalea_leaves.png", front: "block/azalea_leaves.png" },
  pufferfish: { top: "block/blue_ice.png", side: "block/packed_ice.png", front: "block/packed_ice.png" },
  spigot: { top: "block/smithing_table_top.png", side: "block/smithing_table_side.png", front: "block/smithing_table_front.png" },
  bukkit: { top: "block/barrel_top.png", side: "block/barrel_side.png", front: "block/barrel_side.png" },
  fabric: { top: "block/loom_top.png", side: "block/loom_side.png", front: "block/loom_front.png" },
  quilt: { top: "block/pink_wool.png", side: "block/white_wool.png", front: "block/pink_wool.png" },
  forge: { top: "block/anvil_top.png", side: "block/anvil.png", front: "block/anvil.png" },
  neoforge: { top: "block/furnace_top.png", side: "block/furnace_side.png", front: "block/furnace_front_on.png" },
};

const FALLBACK: BlockFaces = {
  top: "block/command_block_side.png",
  side: "block/command_block_side.png",
  front: "block/command_block_front.png",
};

const COLORS: Record<string, string> = {
  vanilla: "#5d9b35",
  paper: "#c9ad7a",
  purpur: "#a77ba7",
  folia: "#6e8f2f",
  pufferfish: "#8db8f2",
  spigot: "#d08b2c",
  bukkit: "#8a6337",
  fabric: "#dbd0b4",
  quilt: "#e07fb0",
  forge: "#4a4a4a",
  neoforge: "#d9622b",
};

export function blockFor(softwareId: string): BlockFaces {
  return BLOCKS[softwareId] ?? FALLBACK;
}

export function colorFor(softwareId: string): string {
  return COLORS[softwareId] ?? "#c88f42";
}

export const STATUS_LABEL: Record<string, string> = {
  stopped: "Stopped",
  starting: "Starting",
  running: "Running",
  stopping: "Stopping",
  crashed: "Crashed",
  recovering: "Recovering",
  error: "Needs attention",
};

export const STATUS_COLOR: Record<string, string> = {
  stopped: "#a0a0a0",
  starting: "#ffff55",
  running: "#55ff55",
  stopping: "#ffaa00",
  crashed: "#ff5555",
  recovering: "#55ffff",
  error: "#ff5555",
};
