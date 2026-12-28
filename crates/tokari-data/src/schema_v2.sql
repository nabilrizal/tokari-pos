-- 0.4.0: a second unit per product, stock, and cost.
ALTER TABLE product_unit ADD COLUMN archived INTEGER NOT NULL DEFAULT 0;

-- Stock is in thousandths of the base unit and equals the sum of stock_move.
ALTER TABLE product ADD COLUMN track_stock INTEGER NOT NULL DEFAULT 0;
ALTER TABLE product ADD COLUMN stock_milli INTEGER NOT NULL DEFAULT 0;
ALTER TABLE product ADD COLUMN min_stock_milli INTEGER NOT NULL DEFAULT 0;
-- Moving average per base unit, in 1/10000 rupiah; NULL while unknown.
ALTER TABLE product ADD COLUMN avg_cost_e4 INTEGER;

-- Cost of the whole line in rupiah, fixed when sold; NULL if unknown then.
ALTER TABLE sale_item ADD COLUMN cost INTEGER;

CREATE TABLE stock_move (
  id TEXT PRIMARY KEY,
  product_id TEXT NOT NULL REFERENCES product(id),
  at TEXT NOT NULL,
  user_id TEXT NOT NULL REFERENCES user(id),
  kind TEXT NOT NULL CHECK (kind IN ('sale','receive','count')),
  qty_milli INTEGER NOT NULL, balance_milli INTEGER NOT NULL,
  cost_e4 INTEGER,
  sale_id TEXT REFERENCES sale(id)
) STRICT;
CREATE INDEX stock_move_product ON stock_move (product_id);
