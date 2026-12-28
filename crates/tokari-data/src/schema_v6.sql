-- 0.8.0: more units and prices, discounts, tax, rounding, and exchanges.
-- Runs with foreign keys off; see Db::apply_migrations.

-- Sold by weight, priced by the cashier, and without VAT.
ALTER TABLE product ADD COLUMN weighed INTEGER NOT NULL DEFAULT 0;
ALTER TABLE product ADD COLUMN open_price INTEGER NOT NULL DEFAULT 0;
ALTER TABLE product ADD COLUMN tax_free INTEGER NOT NULL DEFAULT 0;

-- 1 for barcodes besides the one shown on the product form.
ALTER TABLE product_barcode ADD COLUMN extra INTEGER NOT NULL DEFAULT 0;

ALTER TABLE customer ADD COLUMN level TEXT NOT NULL DEFAULT ''
  CHECK (level IN ('','member','wholesale'));

-- Other prices of a unit, from a quantity on: for everyone, for customers of a
-- level, or for one customer. The lowest that applies is used.
CREATE TABLE unit_price (
  id TEXT PRIMARY KEY,
  product_unit_id TEXT NOT NULL REFERENCES product_unit(id),
  min_qty_milli INTEGER NOT NULL CHECK (min_qty_milli >= 0),
  level TEXT CHECK (level IN ('member','wholesale')),
  customer_id TEXT REFERENCES customer(id),
  price INTEGER NOT NULL CHECK (price >= 0),
  CHECK (level IS NULL OR customer_id IS NULL)
) STRICT;
CREATE INDEX unit_price_unit ON unit_price (product_unit_id);
CREATE INDEX unit_price_customer ON unit_price (customer_id) WHERE customer_id IS NOT NULL;

-- VAT by the day it began. rate is in hundredths of a percent, over
-- base_num/base_den of the price.
CREATE TABLE tax_rate (
  from_date TEXT PRIMARY KEY,
  rate INTEGER NOT NULL CHECK (rate >= 0),
  base_num INTEGER NOT NULL CHECK (base_num > 0),
  base_den INTEGER NOT NULL CHECK (base_den > 0)
) STRICT;
INSERT INTO tax_rate VALUES ('2022-04-01', 1100, 1, 1), ('2025-01-01', 1200, 11, 12);

-- total is what is paid: the lines and rounding. discount is as typed, such as
-- 10% or 5000. The tax columns are NULL for a note without VAT.
ALTER TABLE sale ADD COLUMN rounding INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sale ADD COLUMN discount TEXT NOT NULL DEFAULT '';
ALTER TABLE sale ADD COLUMN discount_by TEXT REFERENCES user(id);
ALTER TABLE sale ADD COLUMN tax_rate INTEGER;
ALTER TABLE sale ADD COLUMN tax_base_num INTEGER;
ALTER TABLE sale ADD COLUMN tax_base_den INTEGER;
ALTER TABLE sale ADD COLUMN tax_inclusive INTEGER;

-- subtotal stays what is paid for the line: unit_price times qty, less discount
-- and note_discount, with tax.
ALTER TABLE sale_item ADD COLUMN list_price INTEGER;
ALTER TABLE sale_item ADD COLUMN price_reason TEXT NOT NULL DEFAULT 'normal';
ALTER TABLE sale_item ADD COLUMN discount_text TEXT NOT NULL DEFAULT '';
ALTER TABLE sale_item ADD COLUMN discount INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sale_item ADD COLUMN note_discount INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sale_item ADD COLUMN tax INTEGER NOT NULL DEFAULT 0;

ALTER TABLE sale_return ADD COLUMN rounding INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sale_return_item ADD COLUMN tax INTEGER NOT NULL DEFAULT 0;

ALTER TABLE draft ADD COLUMN discount TEXT NOT NULL DEFAULT '';
ALTER TABLE draft ADD COLUMN customer_id TEXT REFERENCES customer(id);
ALTER TABLE draft ADD COLUMN leave_by TEXT REFERENCES user(id);
ALTER TABLE draft ADD COLUMN leave_up_to INTEGER NOT NULL DEFAULT 0;
ALTER TABLE draft_line ADD COLUMN list_price INTEGER;
ALTER TABLE draft_line ADD COLUMN price_reason TEXT NOT NULL DEFAULT 'normal';
ALTER TABLE draft_line ADD COLUMN discount TEXT NOT NULL DEFAULT '';

CREATE TABLE payment_new (
  id TEXT PRIMARY KEY,
  sale_id TEXT NOT NULL REFERENCES sale(id),
  method TEXT NOT NULL
    CHECK (method IN ('cash','qris','transfer','card','credit','exchange')),
  amount INTEGER NOT NULL, tendered INTEGER NOT NULL, change INTEGER NOT NULL,
  reference TEXT NOT NULL DEFAULT '',
  pending INTEGER NOT NULL DEFAULT 0
) STRICT;
INSERT INTO payment_new (rowid, id, sale_id, method, amount, tendered, change, reference, pending)
  SELECT rowid, id, sale_id, method, amount, tendered, change, reference, pending FROM payment;
DROP TABLE payment;
ALTER TABLE payment_new RENAME TO payment;
CREATE INDEX payment_sale ON payment (sale_id);
CREATE INDEX payment_pending ON payment (sale_id) WHERE pending = 1;

CREATE TABLE return_payment_new (
  id TEXT PRIMARY KEY,
  return_id TEXT NOT NULL REFERENCES sale_return(id),
  method TEXT NOT NULL
    CHECK (method IN ('cash','qris','transfer','card','credit','exchange')),
  amount INTEGER NOT NULL CHECK (amount >= 0),
  unpaid INTEGER NOT NULL DEFAULT 0
) STRICT;
INSERT INTO return_payment_new (rowid, id, return_id, method, amount, unpaid)
  SELECT rowid, id, return_id, method, amount, unpaid FROM return_payment;
DROP TABLE return_payment;
ALTER TABLE return_payment_new RENAME TO return_payment;
CREATE INDEX return_payment_return ON return_payment (return_id);
