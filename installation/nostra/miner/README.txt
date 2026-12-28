XtraPool miner for Nostra (N)
============================

This program mines Nostra on the XtraPool pool. The Nostra project's own miner
only mines with its own node: it cannot mine on a pool.

What you need
  1. Node.js 22 or later: https://nodejs.org
  2. Nostra installed on this computer (https://nostra.sh):
       Linux, Mac:            curl -fsSL https://nostra.sh/install.sh | sh
       Windows (PowerShell):  irm https://nostra.sh/install.ps1 | iex
     (the miner computes with Nostra's own code; no chain is downloaded for
     pool mining and no wallet is needed on this computer)
  3. A Nostra address, 0x and 64 characters. The pool pays to it.

Windows
  Open pool-miner.cmd with Notepad, put your address on the ADDRESS line, save,
  then double-click pool-miner.cmd.

Linux, Mac
  Put your address on the ADDRESS line of pool-miner.sh, then:  sh pool-miner.sh

Or without the launcher, in a terminal opened in this folder:
  node xtrapool-nostra-miner.mjs --pool xtrapool.net:3349 --address 0x...

Ports
  3349  PPLNS: each block is shared between miners according to their shares
  3350  solo: the block you find is yours, less the pool fee

Options
  --worker NAME     a name for this computer (default: the computer's name)
  --threads N       mining threads (default: all cores but one)
  --light           RandomX with 256 MB instead of 2 GB, about six times slower
  --nostra-app DIR  the "chain" folder of Nostra, if it is not in your home
                    folder (default: nostra/app/chain there)

Your figures: https://xtrapool.net, page "My miner".
