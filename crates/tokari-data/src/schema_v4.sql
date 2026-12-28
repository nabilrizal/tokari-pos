-- 0.6.0: payments other than cash, and customers who owe.

CREATE TABLE customer (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  phone TEXT NOT NULL DEFAULT '',
  -- NULL is no limit, 0 is no credit.
  credit_limit INTEGER CHECK (credit_limit >= 0),
  archived INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL
) STRICT;

ALTER TABLE sale ADD COLUMN customer_id TEXT REFERENCES customer(id);

CREATE TABLE payment_new (
  id TEXT PRIMARY KEY,
  sale_id TEXT NOT NULL REFERENCES sale(id),
  method TEXT NOT NULL CHECK (method IN ('cash','qris','transfer','card','credit')),
  amount INTEGER NOT NULL, tendered INTEGER NOT NULL, change INTEGER NOT NULL,
  reference TEXT NOT NULL DEFAULT '',
  -- 1 until the money has been seen to arrive.
  pending INTEGER NOT NULL DEFAULT 0
) STRICT;
INSERT INTO payment_new (rowid, id, sale_id, method, amount, tendered, change)
  SELECT rowid, id, sale_id, method, amount, tendered, change FROM payment;
DROP TABLE payment;
ALTER TABLE payment_new RENAME TO payment;
CREATE INDEX payment_sale ON payment (sale_id);
CREATE INDEX payment_pending ON payment (sale_id) WHERE pending = 1;

-- What a customer owes is the sum of amount: goods taken add, payments and
-- returns subtract.
CREATE TABLE debt_move (
  id TEXT PRIMARY KEY,
  customer_id TEXT NOT NULL REFERENCES customer(id),
  at TEXT NOT NULL,
  business_date TEXT NOT NULL,
  user_id TEXT NOT NULL REFERENCES user(id),
  kind TEXT NOT NULL CHECK (kind IN ('sale','payment','return')),
  amount INTEGER NOT NULL,
  sale_id TEXT REFERENCES sale(id),
  due_date TEXT,
  -- For a payment.
  method TEXT CHECK (method IN ('cash','qris','transfer','card')),
  reference TEXT NOT NULL DEFAULT '',
  shift_id TEXT REFERENCES shift(id)
) STRICT;
CREATE INDEX debt_move_customer ON debt_move (customer_id);
CREATE INDEX debt_move_shift ON debt_move (shift_id);
CREATE INDEX debt_move_date ON debt_move (business_date);

-- How a return was paid back. unpaid is 1 where money that never arrived is no
-- longer expected.
CREATE TABLE return_payment (
  id TEXT PRIMARY KEY,
  return_id TEXT NOT NULL REFERENCES sale_return(id),
  method TEXT NOT NULL CHECK (method IN ('cash','qris','transfer','card','credit')),
  amount INTEGER NOT NULL CHECK (amount >= 0),
  unpaid INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX return_payment_return ON return_payment (return_id);
INSERT INTO return_payment (id, return_id, method, amount)
  SELECT id, id, 'cash', total FROM sale_return;

CREATE TABLE cash_move_new (
  id TEXT PRIMARY KEY,
  shift_id TEXT NOT NULL REFERENCES shift(id),
  at TEXT NOT NULL,
  user_id TEXT NOT NULL REFERENCES user(id),
  kind TEXT NOT NULL CHECK (kind IN ('in','out','drop')),
  amount INTEGER NOT NULL CHECK (amount > 0),
  reason TEXT NOT NULL
) STRICT;
INSERT INTO cash_move_new (rowid, id, shift_id, at, user_id, kind, amount, reason)
  SELECT rowid, id, shift_id, at, user_id, kind, amount, reason FROM cash_move;
DROP TABLE cash_move;
ALTER TABLE cash_move_new RENAME TO cash_move;
CREATE INDEX cash_move_shift ON cash_move (shift_id);
