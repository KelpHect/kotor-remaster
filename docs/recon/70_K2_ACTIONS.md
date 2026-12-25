# Recon 70 - KotOR 2 script actions

`swkotor2.exe` SHA-256 `6a522e71631dcee93467bd2010f3b23d9145326e1e2e89305f13ab104dbbffef` (Steam, build 817494).

## The table

| | K1 | K2 |
|---|---|---|
| Actions | 772 | 877 |
| Initialiser, writes the handlers into the table at +0xc | 0x0054c960 | 0x00665f50 |
| Its last call, which adds the minigame actions | 0x005cd2c0 | 0x006f5b80 |
| Dispatcher | 0x0052c0d0 | 0x00668fd0 |

Every id from 0 to 876 has a handler. Handlers get the id and the number of arguments; an id outside the table, or
without a handler, ends the script with -2002. Failed pops end it with -2001, failed pushes with -2000. All of this is
as in K1.

Ids 0 to 767 are the same actions in both games. **Ids 768 to 771 are not**: K1's four late additions moved to 805 to
808, so a table of K1 must not be extended at its end but changed from 768 on.

| K1 | Action | K2 |
|---|---|---|
| 768 | IsMoviePlaying | 805 |
| 769 | QueueMovie | 806 |
| 770 | PlayMovieQueue | 807 |
| 771 | YavinHackCloseDoor | 808 (YavinHackDoorClose) |

How to look one up: `python tools/analysis/re_lookup.py --game k2 action GetInfluence`.

## Actions that only K2 has

"Scripts" counts the different shipped scripts that call the action (all modules and `scripts.bif`). Offsets are those
of K2's objects. "Effect 111" is the type number of an effect, "state" the first number of effect type 8, which holds
or changes a creature. What a system does behind the action is in `71_K2_SYSTEMS.md`.

| Id | Action | Handler | Scripts | What it does |
|---|---|---|---|---|
| 768 | GetScriptParameter | 0x00699ca0 | 868 | Gives one of the five numbers that the dialogue node (or other caller) handed to the running script; any other index gives 0. The numbers sit in the script machine at its start, see 71. |
| 769 | SetFadeUntilScript | 0x00699db0 | 104 | The screen stays black after the current fade until a script starts the next fade in. A flag in the in-game interface (+0x1024), cleared when a module loads (0x00533830). |
| 770 | EffectForceBody | 0x006746a0 | 1 | Effect 110 with the power level: Force Body, where powers cost vitality instead of Force points. |
| 771 | GetItemComponent | 0x0067de50 | none | Runs the handler of GetGold, so it gives credits, not components. |
| 772 | GetItemComponentPieceValue | 0x0067df50 | none | Runs the handler of GetGoldPieceValue: the price of the item. |
| 773 | ShowChemicalUpgradeScreen | 0x00699df0 | 1 | Opens the lab station screen for that character (0x007cdaa0, panel `chemical_p`), pauses the game and switches to menu input. |
| 774 | GetChemicals | 0x0067e000 | none | Chemicals of a creature: the party table's shared count (+0x178) when it is a party member, else its own (+0x1108); for a placeable the stack of its credits item. |
| 775 | GetChemicalPieceValue | 0x0067e100 | none | Price of the item divided by 20: what it is worth in chemicals. |
| 776 | GetSpellForcePointCost | 0x006883f0 | 1 | Force points that the power now running in this script cost its caster, creature or placeable (+0x208). Power scripts read it to scale or refund. |
| 777 | EffectFury | 0x00674c30 | 1 | Effect 111: Force Fury. |
| 778 | EffectBlind | 0x006726d0 | 2 | Effect 73 with state 16: blind. |
| 779 | EffectFPRegenModifier | 0x00674950 | none | Effect 112: changes the regeneration of Force points by a percentage. |
| 780 | EffectVPRegenModifier | 0x00674ac0 | 1 | Effect 113: changes the regeneration of vitality points by a percentage. |
| 781 | EffectCrush | 0x00672830 | 1 | Effect 8 with state 15: held and crushed (Force Crush). |
| 782 | SWMG_GetSwoopUpgrade | 0x006f8a10 | 7 | Level of the swoop upgrade in a slot (engine, accelerator, frame) as the minigame loaded it; 0 when the pop fails. |
| 783 | GetFeatAcquired | 0x0067e1b0 | none | Whether the creature knows the feat, even when it has no uses left (GetHasFeat asks for uses). |
| 784 | GetSpellAcquired | 0x0067e590 | 24 | Whether the creature knows the power, even when it can't use it now. |
| 785 | ShowSwoopUpgradeScreen | 0x00699e50 | 1 | Opens the swoop upgrade screen (0x007cdda0, panel `swoopup_p`). |
| 786 | GrantFeat | 0x006884b0 | 2 | Gives the feat at once. |
| 787 | GrantSpell | 0x006884b0 | 13 | Gives the power at once, to the creature's last class. |
| 788 | SpawnMine | 0x00694470 | 2 | Makes an active mine trigger at a location: type is the row of `traps.2da`, the two DCs are the given ones plus the row's modifiers, the script is the row's; the faction is the creator's. |
| 789 | SWMG_GetTrackPosition | 0x006f8a90 | 1 | World position of the track piece that a follower rides on. |
| 790 | SWMG_SetFollowerPosition | 0x006f8b60 | 1 | Named for the follower but takes only a vector and puts the player's vehicle back at its start: animations and speeds reset, offset 0 (0x0083e820). The vector is not used. |
| 791 | SetFakeCombatState | 0x00699e80 | 12 | Puts a creature into the combat stance without a fight, or takes it out. A real fight is never switched off by it: the state remembers whether it was faked (creature +0x11e8). |
| 792 | SWMG_DestroyMiniGameObject | 0x006f8bd0 | 3 | Takes an enemy or obstacle out of the running minigame. |
| 793 | GetOwnerDemolitionsSkill | 0x00686ac0 | 4 | Demolitions skill of whoever set the mine, or placed the trap on the door or placeable. |
| 794 | SetOrientOnClick | 0x00699f60 | 30 | Whether the creature turns to the player when clicked (+0x248, saved as `NotReorienting`; read at 0x0077cf70). |
| 795 | GetInfluence | 0x00687230 | 13 | Influence with a roster member, 0 to 100; -1 means that it was never set. |
| 796 | SetInfluence | 0x00687230 | 1 | Sets influence, clamped to 0 to 100, shows the gain or loss notice, and moves the companion's alignment (71). |
| 797 | ModifyInfluence | 0x00687230 | 5 | Adds to influence; an unset value counts as 50 first. Clamp, notice and alignment as above. |
| 798 | GetRacialSubType | 0x00699ff0 | none | Subrace of a creature, -1 for other objects. |
| 799 | IncrementGlobalNumber | 0x0068d410 | 189 | Adds to a global number and stops at 127, because global numbers are signed bytes. |
| 800 | DecrementGlobalNumber | 0x0068d410 | 3 | Subtracts from a global number and stops at -128. |
| 801 | SetBonusForcePoints | 0x0069a0c0 | none | Sets the extra Force points of a creature (+0x11f4) and shows a gain or loss notice for the player character. |
| 802 | AddBonusForcePoints | 0x0069a1f0 | 5 | Adds to them, with the same notice. |
| 803 | GetBonusForcePoints | 0x0069a300 | none | Gives them. |
| 804 | SWMG_SetJumpSpeed | 0x006f8c50 | 1 | Upward speed of the player's vehicle (minigame +0x118). |
| 805 | IsMoviePlaying | 0x0069a3a0 | none | K1's action 768. |
| 806 | QueueMovie | 0x0069a3f0 | 8 | K1's action 769. |
| 807 | PlayMovieQueue | 0x0069a4d0 | 10 | K1's action 770. |
| 808 | YavinHackDoorClose | 0x0069a520 | 1 | K1's action 771: closes a door at once, without the door's own checks. |
| 809 | EffectDroidConfused | 0x00672930 | none | Effect 8 with state 16: a confused droid. |
| 810 | IsStealthed | 0x0068bcf0 | 74 | Whether stealth mode is on (mode bit 1). |
| 811 | IsMeditating | 0x0068bd70 | 1 | Whether the creature meditates: its mode byte (+0x110c) is 1. AI action 0x005d2ea0 sets it. |
| 812 | IsInTotalDefense | 0x0068be00 | none | Whether it is in total defense: mode byte 0 (AI action 0x005d29f0 sets it), or the round's chosen attack is 13. |
| 813 | SetHealTarget | 0x0069a580 | 53 | Remembers whom a healer wants to heal (creature +0x5ac). |
| 814 | GetHealTarget | 0x0069a600 | 53 | Gives it back; invalid when unset. |
| 815 | GetRandomDestination | 0x0069a680 | 56 | A reachable point within a square of plus or minus the range around the creature. Up to 20 tries: when the straight way is blocked the distance shrinks to 75 %, below 2.5 m it turns; without success the creature's own position. |
| 816 | IsFormActive | 0x0068be80 | 1 | Whether this form is the creature's active one; the lightsaber forms 258 to 264 only count while the right hand holds a lightsaber. |
| 817 | GetSpellFormMask | 0x00688590 | none | Bit mask of the Force forms that help a power (`spells.2da`). |
| 818 | GetSpellBaseForcePointCost | 0x00688620 | 53 | Cost of a power before alignment and forms change it. |
| 819 | SetKeepStealthInDialog | 0x0069ac00 | 25 | Lets party members stay in stealth while a dialogue runs (read when a dialogue is loaded, 0x006c53f0, and offered, 0x0079c5b0). |
| 820 | HasLineOfSight | 0x0069ac60 | 54 | Whether nothing in the area blocks the line between two points; the two objects are left out of the test. |
| 821 | ShowDemoScreen | 0x0069aec0 | none | Shows a full-screen picture with text for a time. A leftover of the demo. |
| 822 | ForceHeartbeat | 0x00679810 | 5 | Runs a creature's heartbeat script now and restarts its heartbeat clock. |
| 823 | EffectForceSight | 0x00674810 | 1 | Effect 114: Force Sight. |
| 824 | IsRunning | 0x0069b060 | 3 | Whether the creature runs (state of its client object). |
| 825 | SWMG_PlayerApplyForce | 0x006f8ca0 | 5 | Pushes the player's vehicle: sideways speed from x, upward speed from z. |
| 826 | SetForfeitConditions | 0x00694980 | 11 | Bit mask of what a duel forbids, kept in the party table (+0x250): powers 1, items 2, weapons 4, any but the Dxun sword 8, armor 16, ranged 32, lightsabers 64, items other than shields 128. Checked at 0x0056d6f0, 0x0057b4c0, 0x0058b360 and 0x0065be70. |
| 827 | GetLastForfeitViolation | 0x00686c00 | 1 | The forbidden thing that a party member did last (+0x24c). |
| 828 | ModifyReflexSavingThrowBase | 0x00686ff0 | 2 | Adds to the creature's base reflex save for good. |
| 829 | ModifyFortitudeSavingThrowBase | 0x00686ff0 | 1 | Adds to the base fortitude save. |
| 830 | ModifyWillSavingThrowBase | 0x00686ff0 | 3 | Adds to the base will save. |
| 831 | GetScriptStringParameter | 0x00699d10 | 107 | The string that the dialogue node handed to the script. |
| 832 | GetObjectPersonalSpace | 0x00687180 | 241 | Personal space of a creature in metres, 0 for other objects. |
| 833 | AdjustCreatureAttributes | 0x00686c80 | 15 | Adds to a base ability for good. |
| 834 | SetCreatureAILevel | 0x0066b640 | 34 | Sets how often a creature is simulated, 0 to 4, and remembers the old level. |
| 835 | ResetCreatureAILevel | 0x0066b800 | 3 | Back to the remembered level. |
| 836 | AddAvailablePUPByTemplate | 0x0069b100 | none | Makes a puppet available from a template: slot 0 to 2, saved in the game in progress like a companion. |
| 837 | AddAvailablePUPByObject | 0x0069b220 | 2 | The same from a creature that stands in the area. |
| 838 | AssignPUP | 0x0069b2c0 | 2 | Makes a roster member the owner of a puppet slot. |
| 839 | SpawnAvailablePUP | 0x0069b350 | 5 | Creates the puppet in the area at a safe point near the location. |
| 840 | AddPartyPuppet | 0x0069b440 | none | Adds a puppet to the party, next to the three members. AI level becomes 4. |
| 841 | GetPUPOwner | 0x0069b530 | 54 | Owner of a puppet that is in the party. |
| 842 | GetIsPuppet | 0x0069b5e0 | 54 | Whether the creature is a puppet. |
| 843 | ActionFollowOwner | 0x0069b660 | 54 | Queues AI action 70: follow the owner within the range. Only for puppets. |
| 844 | GetIsPartyLeader | 0x0069b720 | 142 | Whether this is the character that the player controls. |
| 845 | GetPartyLeader | 0x0069b7c0 | 201 | The character that the player controls. Same handler as GetPCSpeaker. |
| 846 | RemoveNPCFromPartyToBase | 0x0069b840 | 32 | Takes a companion out of the party and removes the creature from the area; it stays available at the base. |
| 847 | CreatureFlourishWeapon | 0x0066b8a0 | 19 | Plays the weapon flourish and lights lightsabers, unless one played in the last second or the creature is dead. |
| 848 | EffectMindTrick | 0x00672930 | 1 | Effect 8 with state 18: Mind Trick. |
| 849 | EffectFactionModifier | 0x00674530 | 1 | Effect 115: another faction while the effect lasts. |
| 850 | ChangeObjectAppearance | 0x0066b770 | 3 | Another row of `appearance.2da` for a creature, for good. |
| 851 | GetIsXBox | 0x0069b940 | 14 | Always false. |
| 852 | EffectDroidScramble | 0x00672930 | 1 | Effect 8 with state 19: Droid Scramble. |
| 853 | ActionSwitchWeapons | 0x0069b980 | 53 | Queues AI action 71: change to the other weapon set. |
| 854 | PlayOverlayAnimation | 0x0068f440 | 2 | Plays an animation over the others. Only constant 123 (dive roll) does something. |
| 855 | UnlockAllSongs | 0x0069ba00 | 1 | Unlocks all music in the main menu (`UnlockedPlanetSongs` = 0x7ff in the settings file). |
| 856 | DisableMap | 0x0069bb00 | 4 | Locks or unlocks the map (party table +0x258, read at 0x00750790 and 0x00894320). |
| 857 | DetonateMine | 0x0069bb60 | 1 | Sets a mine off as if it had been triggered: it fades out and is destroyed. |
| 858 | DisableHealthRegen | 0x0069bc10 | 2 | Stops the vitality regeneration of everybody (party table +0x25c, read at 0x0056a230). |
| 859 | SetCurrentForm | 0x00691020 | 1 | Makes a form active, when the creature knows it. |
| 860 | SetDisableTransit | 0x0069bc70 | 2 | Takes the travel buttons off the map screen of this area (area +0x2e0, read at 0x00894320). |
| 861 | SetInputClass | 0x0069bcf0 | 2 | Switches the input set (0 to 5: in game, menu, dialogue, minigame and so on). |
| 862 | SetForceAlwaysUpdate | 0x0069bd50 | 9 | The object counts as seen and near for perception, visibility lists and updates (+0x260; 0x00576dc0, 0x005d0f30, 0x0063dd30). |
| 863 | EnableRain | 0x0069bde0 | none | Rain on at full strength or off. |
| 864 | DisplayMessageBox | 0x0069bea0 | 2 | A message box with an optional icon; the game waits for OK. |
| 865 | DisplayDatapad | 0x0069c020 | 2 | Shows the description of a datapad item in a message box. |
| 866 | RemoveHeartbeat | 0x0068fdc0 | 11 | Empties the heartbeat script of a placeable. |
| 867 | RemoveEffectByID | 0x0068f9b0 | 7 | Removes all effects whose first number is this one (for a visual effect: its row). |
| 868 | RemoveEffectByExactMatch | 0x0068fb20 | 1 | Removes one effect of the same type with the same first two numbers. |
| 869 | AdjustCreatureSkills | 0x00686ee0 | 2 | Adds to the rank of a skill for good. |
| 870 | GetSkillRankBase | 0x00687fe0 | 2 | Rank of a skill without ability, feats and items. |
| 871 | EnableRendering | 0x00698190 | 4 | Hides or shows an object with everything it holds or wears; it stays in the area. |
| 872 | GetCombatActionsPending | 0x0069c200 | 39 | Whether the creature's combat round still has a queued action. |
| 873 | SaveNPCByObject | 0x0069c2c0 | none | Writes a creature as the saved state of a roster slot, without the slot having to be available. |
| 874 | SavePUPByObject | 0x0069c340 | none | The same for a puppet slot. |
| 875 | GetIsPlayerMadeCharacter | 0x0069c3c0 | 1 | Whether this is the character that the player made. K2 needs the question because the player can control others. |
| 876 | RebuildPartyTable | 0x0069c460 | 1 | Finds the companions of the area by their tags and enters them into the party table again. A repair for one broken save state. |

## Shared actions that behave differently

All 561 handlers behind ids 0 to 767 were compared pairwise (calls, constants, strings by tool; every flagged pair by
reading). What isn't listed below behaves the same in the handler itself. A handler that behaves the same can still
end in a rule that K2 changed: an effect it creates, a level-up, a dialogue. Those rules are in `71_K2_SYSTEMS.md`.

| Id | Action | K1 | K2 | Difference |
|---|---|---|---|---|
| 30 | GetItemPossessedBy | 0x0053a390 | 0x00681050 | Looks through 20 equipment slots instead of 18: the second weapon set counts. |
| 31 | CreateItemOnObject | 0x0052f570 | 0x0066f480 | A fourth argument hides the "item received" notice. The notice now names the item. The new item's flag for "dropped by a script" is set as before. |
| 40, 300 | ActionPlayAnimation, PlayAnimation | 0x00540550 | 0x0068db00 | Creature animations 33 to 46 and 121, 122 and 124 are new. Constant 19 plays 10001 (K1 plays 10118 for 19 and 20). Constant 116 is gone (its animation, 10150, is now 45). A number above 10000 is a row of `animations.2da` plus 10000. |
| 82 | EffectResurrection | 0x00533660 | 0x00675e40 | Takes the percentage of vitality to come back with, at least 1 point (0x00599050). 0 gives 1 point, as in K1. |
| 133 | EffectDeath | 0x005313f0 | 0x00672930 | A third argument keeps the body from fading. |
| 150 | SetItemStackSize | 0x00546630 | 0x006971f0 | The gained or lost notice appears only when a party member holds the item. K1 shows it for everybody. |
| 169 | ResistForce | 0x00541cc0 | 0x006900f0 | A power whose resistance flag is 2 gives 0 (not resisted); K1 gives -1. |
| 173, 412 | ChangeFaction, ChangeToStandardFaction | 0x0052f2f0 | 0x0066f0a0 | Also works on triggers, which lets a mine change sides. |
| 180 | EffectVisualEffect | 0x005346b0 | 0x006772e0 | Row 8000 becomes 8002 when frame buffer effects are off or the graphics card lacks them. |
| 201 | AdjustAlignment | 0x0052dfe0 | 0x0066cb50 | For the player's own character the shift is also added up in the global numbers `G_PC_Light_Total` and `G_PC_Dark_Total`, each up to 127. The companions' alignment then follows (71, influence). A fourth argument suppresses the sum, the companions and the notice. |
| 204 | ActionStartConversation | 0x0052d5b0 | 0x0066ad10 | Three more arguments: x and y of the bark bubble, and whether the speaker keeps its action queue (K1 never clears it, K2 does unless told). Nothing starts while the whole party is down. Party members who are down get up with 2 % vitality first. The speaker's AI level goes up to 3, K1 only lifts 0 to 1. |
| 238 | GetPCSpeaker | 0x0053c9c0 | 0x0069b7c0 | The character that the player controls now. K1 gives the creature bound to the player's connection. |
| 241 | DestroyObject | 0x0052ff20 | 0x00670760 | A fifth argument suppresses the notice. A puppet's slot is cleared as well as a companion's. |
| 299 | GetReflexAdjustedDamage | 0x0053cc30 | 0x00687a00 | With feat 125 (evasion) a successful save avoids all damage instead of half. |
| 320 | GetIsInCombat | 0x00539d80 | 0x00680000 | With a second argument only a real fight counts, not a stance from SetFakeCombatState. |
| 354 | ShowUpgradeScreen | 0x00543990 | 0x00692e50 | Four more arguments: the character who does the work, no item creation, no upgrades, and a 2DA that replaces `itemcreate.2da`. It opens the selection screen (0x007cd7e0) instead of K1's upgrade screen. |
| 367 | AddJournalQuestEntry | 0x005483f0 | 0x0066c160 | Shows the experience notice itself; K1 leaves that to the experience. |
| 389 | AddMultiClass | 0x0052ddc0 | 0x0066c7a0 | For anyone but the player's own character only that creature gets the missing experience, and it levels up by itself when that option is on. K1 always pays the whole party. |
| 428, 429 | MusicBackgroundChangeDay, ...Night | 0x0053ffb0 | 0x0068d160 | A third argument says that the track comes from the streamed music. |
| 508, 510 | EnableVideoEffect, DisableVideoEffect | 0x005471e0, 0x00547220 | 0x006986e0, 0x00698750 | Also set and clear a flag in the in-game interface (+0x1028). While it is set, the cameras of a dialogue don't replace the effect (0x007c41f0, 0x007c6530). |
| 518, 519 | StartCreditSequence, IsCreditSequenceInProgress | 0x005473e0, 0x005473b0 | 0x00698980, 0x00698930 | Starting does nothing in this build: the function it calls (0x0042a470) is empty. |
| 520 | SWMG_SetLateralAccelerationPerSecond | 0x005cd230 | 0x006f8920 | Multiplies by 1 + 2 x the player's dexterity modifier. |
| 548, 549 | GetFirstPC, GetNextPC | 0x0053c920 | 0x006875e0 | The next ones are the two other party members in slot order (0x005ff3b0). K1's next is the next player, so never anybody. |
| 564 | EndGame | 0x00535570 | 0x00678690 | The credits or menu follow after 60 s instead of 5 s. |
| 671 | BarkString | 0x00548900 | 0x0066dd30 | Two more arguments place the bubble on the screen. |
| 712 | ShowPartySelectionGUI | 0x005438b0 | 0x00692ce0 | A fourth argument allows the player to cancel. |
| 733 | PlayMovie | 0x00540ed0 | 0x0068e720 | A second argument keeps the music running under the movie. |
| 748 | GetIsLiveContentAvailable | 0x00547ab0 | 0x00699240 | Packages 1 to 6 instead of 1 to 7. |
| 750 | SetGoodEvilValue | 0x00547be0 | 0x006993b0 | Writes the value, clamped to 0 to 100. K1 goes through the alignment change with its side effects. |
| 764 | GetCheatCode | 0x00547e90 | 0x006997b0 | Always 0. |

## New arguments in the scripts

The compiled scripts carry all arguments of the K2 prototypes, defaults included: CreateItemOnObject is called with 4
(544 calls), DestroyObject with 5 (1012), ActionStartConversation with 15 (883), GetIsInCombat with 2 (375),
EffectDeath with 3, AdjustAlignment with 4 (one call has 3), ShowUpgradeScreen with 5, PlayMovie with 2,
ShowPartySelectionGUI with 4. BarkString comes with 2 (30 calls) and with 4 (15), so handlers must look at the count.

## Script constants that changed

| Constant | K1 | K2 |
|---|---|---|
| NUM_INVENTORY_SLOTS | 18 | 20 (18 and 19 are the second weapon set) |
| NPC_CANDEROUS, NPC_HK_47, NPC_T3_M4 | 1, 3, 7 | 2, 5, 8; the other roster numbers are new people |
| PLANET_DANTOOINE, PLANET_KORRIBAN | 3, 7 | 0, 3; the rest of the list is new as well |
| STANDARD_FACTION | up to 20 | 21 self-loathing, 22 one on one, 23 party puppet |
| AI level | not named | 0 very low to 4 very high |
