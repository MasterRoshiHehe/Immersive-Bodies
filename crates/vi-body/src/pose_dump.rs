//! Where every body and clothing bone is at the moment of a clip report, so that a fit can be rebuilt offline exactly
//! as it was on screen.

use std::collections::BTreeMap;

use crate::bones::joaat32;
use crate::jiggle::{Layout, Pose};
use crate::rva::bone_index_from_tag;

/// Bones that carry the body and the clothes, without face, hands and feet.
const NAMES: [&str; 560] = [
    "SKEL_ROOT", "SKEL_Pelvis", "SKEL_L_Thigh", "SKEL_L_Calf", "BM_L_Metatarsals", "BM_L_Sole",
    "PH_L_GroundReference", "PH_L_Heel", "BM_L_Calf", "BM_L_AnkleCounter", "MH_L_Knee", "MH_L_KneeCrease",
    "MH_L_Calf", "RB_L_Thigh01", "BM_L_Thigh", "BM_L_ThighInner", "MH_L_Thigh", "RB_L_Thigh03", "MH_L_KneeRear",
    "BM_L_Quadriceps", "RB_L_Thigh02", "BM_L_Hamstrings", "RB_L_Hip", "RB_L_ThighRoll", "SKEL_R_Thigh",
    "SKEL_R_Calf", "BM_R_Metatarsals", "BM_R_Sole", "PH_R_GroundReference", "PH_R_Heel", "BM_R_Calf",
    "BM_R_AnkleCounter", "MH_R_Knee", "MH_R_KneeCrease", "MH_R_Calf", "RB_R_Thigh01", "BM_R_Thigh",
    "BM_R_ThighInner", "MH_R_Thigh", "RB_R_Thigh03", "MH_R_KneeRear", "BM_R_Quadriceps", "RB_R_Thigh02",
    "BM_R_Hamstrings", "RB_R_Hip", "RB_R_ThighRoll", "HH_R_ThighSide", "BM_pelvis", "BM_L_Butt", "MH_L_Butt",
    "BM_L_Pelvis", "BM_pelvisFront", "BM_pelvisRear", "BM_pelvisRearLo", "BM_R_Butt", "MH_R_Butt",
    "BM_R_Pelvis", "BM_Stomach_low", "BM_Stomach_L_low", "Tuck_L_Tgt", "HH_L_WaistRear_Root", "HH_L_WaistRear",
    "BM_Stomach_R_low", "Tuck_R_Tgt", "HH_R_WaistFront_Root", "HH_R_WaistFront", "HH_R_WaistRear_Root",
    "HH_R_WaistRear", "HH_R_WaistSide_Root", "HH_R_WaistSide", "HH_R_WaistFront_Reverse_Root",
    "HH_R_WaistFront_Reverse", "BM_Stomach_WeaponTuck", "MH_R_HipFront", "MH_L_HipFront", "MH_L_HipSide",
    "MH_R_HipSide", "PH_CarriableWaist", "SKEL_Spine_Root", "SKEL_Spine0", "SKEL_Spine1", "SKEL_Spine2",
    "SKEL_Spine3", "SKEL_Spine4", "SKEL_Spine5", "SKEL_Spine6", "SKEL_L_Clavicle", "SKEL_L_UpperArm",
    "BM_L_Brachioradialis", "OH_L_Arm_Twist", "RB_L_Shoulder01", "BM_L_UpperArm", "BM_L_BicepDefinition",
    "MH_L_Bicep", "RB_L_Shoulder03", "BM_L_UpperArmLo", "MH_L_TricepLower", "RB_L_Shoulder02",
    "MH_L_BicepBulge", "BM_L_DeltoidDefinition", "BM_L_Tricep", "BM_L_Bicep", "BM_L_Clavicle", "BM_L_Armpit",
    "MH_L_ArmPit", "BM_L_DeltoidMid", "BM_L_DeltoidBack", "BM_L_DeltoidFront", "BM_L_Trapezius", "BM_L_Scapula",
    "SKEL_L_Acromion", "BM_L_Deltoid", "SKEL_L_Scapula", "MH_L_Tricep", "MH_L_TrapeziusLo", "UV_L_Scapular",
    "MH_L_Teres", "MH_L_Collarbone", "PH_L_CarriableShoulder", "OH_LookDir", "BM_L_Cheek", "BM_Chin",
    "BM_L_Mastoid2", "BM_R_Mastoid2", "BM_Throat2", "Ponytail_Root", "EarRig_L_Canal", "EarRig_L_Inner",
    "EarRig_L_Lobe", "FB_Earring_Alt01_L_Root", "FB_Earring_Alt02_L_Root", "EarRig_L_Side", "EarRig_L_Top",
    "EarRig_R_Canal", "EarRig_R_Inner", "EarRig_R_Lobe", "FB_Earring_Alt01_R_Root", "FB_Earring_Alt02_R_Root",
    "EarRig_R_Side", "EarRig_R_Top", "FB_Root", "FB_Teeth_Root_Bot", "FB_Teeth_Main_Bot",
    "FB_Teeth_Additive_Bot", "FB_MaskLeft", "FB_MaskMain", "FB_MaskRight", "FB_Teeth_L_Canine00_Bot",
    "FB_Teeth_L_Canine01_Bot", "FB_Teeth_L_Incisor00_Bot", "FB_Teeth_L_Incisor01_Bot",
    "FB_Teeth_L_Incisor10_Bot", "FB_Teeth_L_Incisor11_Bot", "FB_Teeth_R_Canine00_Bot",
    "FB_Teeth_R_Canine01_Bot", "FB_Teeth_R_Incisor00_Bot", "FB_Teeth_R_Incisor01_Bot",
    "FB_Teeth_R_Incisor10_Bot", "FB_Teeth_R_Incisor11_Bot", "FB_MaskLeftCheek", "FB_MaskRightCheek",
    "FB_MaskTop", "FB_Teeth_Root_Top", "FB_Teeth_Main_Top", "FB_L_MouthBag", "FB_R_MouthBag",
    "FB_Teeth_L_Canine00_Top", "FB_Teeth_L_Canine01_Top", "FB_Teeth_L_Incisor00_Top",
    "FB_Teeth_L_Incisor01_Top", "FB_Teeth_L_Incisor10_Top", "FB_Teeth_L_Incisor11_Top",
    "FB_Teeth_R_Canine00_Top", "FB_Teeth_R_Canine01_Top", "FB_Teeth_R_Incisor00_Top",
    "FB_Teeth_R_Incisor01_Top", "FB_Teeth_R_Incisor10_Top", "FB_Teeth_R_Incisor11_Top", "PH_GlassesRoot",
    "PH_Glasses", "PH_Glasses_Loc", "PH_Hat", "PH_Hat_loc", "PH_ScubaMask", "BM_R_Cheek", "PH_Look",
    "FB_Earring_R_Root", "TGT_R_Earring", "FB_Earring_L_Root", "TGT_L_Earring", "MH_L_Trap", "BM_L_Trap",
    "MH_R_Trap", "BM_R_Trap", "BM_L_Mastoid1", "BM_R_Mastoid1", "BM_Throat1", "SKEL_R_Clavicle",
    "SKEL_R_UpperArm", "BM_R_Brachioradialis", "OH_R_Arm_Twist", "RB_R_Shoulder01", "BM_R_UpperArm",
    "BM_R_BicepDefinition", "MH_R_Bicep", "RB_R_Shoulder03", "BM_R_UpperArmLo", "MH_R_TricepLower",
    "RB_R_Shoulder02", "MH_R_BicepBulge", "BM_R_Bicep", "BM_R_Tricep", "BM_R_DeltoidDefinition",
    "BM_R_Clavicle", "BM_R_Armpit", "MH_R_ArmPit", "BM_R_DeltoidMid", "BM_R_DeltoidFront", "BM_R_DeltoidBack",
    "BM_R_Scapula", "BM_R_Trapezius", "SKEL_R_Acromion", "BM_R_Deltoid", "SKEL_R_Scapula", "MH_R_Tricep",
    "MH_R_TrapeziusLo", "UV_R_Scapular", "MH_R_Teres", "MH_R_Collarbone", "PH_R_CarriableShoulder",
    "BM_L_Mastoid0", "BM_R_Mastoid0", "BM_Throat0", "PH_CarriableChest", "OH_Spine01", "OH_Spine00",
    "OH_R_Clavicle", "OH_L_Clavicle", "BM_Spine5", "MH_RibUpper", "MH_Sternum", "BM_L_Pectoralis",
    "BM_L_PectoralisLo", "BM_R_Pectoralis", "BM_R_PectoralisLo", "MH_L_PecUpper", "MH_L_BraStrap",
    "MH_R_PecUpper", "MH_R_BraStrap", "SKEL_L_Collarbone", "MH_L_Pec", "SKEL_R_Collarbone", "MH_R_Pec",
    "MH_TrapRearUpper", "BM_RearSpine5", "PH_BackpackPlayer", "PH_L_StrapShoulder", "PH_L_StrapHip",
    "PH_R_StrapShoulder", "PH_R_StrapHip", "BM_Spine4", "BM_L_Spine4", "BM_R_Spine4", "MH_RibMid",
    "BM_L_Breast", "SEC_L_Full_Breast", "SEC_L_Mid_Breast", "BM_L_Bot_Breast", "BM_L_Top_Breast", "BM_Cleavage",
    "MH_BraStrap", "BM_R_Breast", "SEC_R_Full_Breast", "SEC_R_Mid_Breast", "BM_R_Bot_Breast", "BM_R_Top_Breast",
    "BM_RearSpine4", "PH_RifleSupport_Alt1", "PH_RifleSupport", "HH_L_BackUpper_Root", "HH_L_BackUpper",
    "HH_R_BackUpper_Root", "HH_R_BackUpper", "HH_R_BackUpper_Gun", "HH_R_BackUpper_02", "BM_Spine3",
    "BM_L_Spine3", "BM_L_Spine3Pinch", "BM_R_Spine3", "BM_R_Spine3Pinch", "MH_RibLo", "BM_StomachUpper",
    "BM_RearSpine3", "PH_R_Breast", "PH_L_Breast", "HH_R_ChestFront_Root", "HH_R_ChestFront", "BM_Spine2",
    "BM_L_Spine2", "MH_L_Latissimus", "BM_R_Spine2", "MH_R_Latissimus", "MH_diaphragm", "BM_RearSpine2",
    "BM_Spine1", "BM_L_Spine1", "BM_R_Spine1", "BM_Stomach", "BM_RearSpine1", "MH_BeltLoop", "BM_Spine0",
    "BM_L_RearSpine0", "MH_L_BeltLoop", "BM_L_Spine0", "MH_L_Hip", "BM_R_RearSpine0", "MH_R_BeltLoop",
    "BM_R_Spine0", "MH_R_Hip", "BM_RearSpine0", "PH_DufflePlayer_SM", "PH_DufflePlayer", "PH_DuffleDrop_SM",
    "OH_FacingDir", "OH_UpperFixup", "OH_Mover", "OH_Pelvis", "OH_TorsoDir", "OH_Pelvis_Recoil", "OH_Root_IK",
    "PH_GroundReference", "OH_SourcePoseDirection_01", "OH_SourcePoseDirection_02", "OH_TargetPoseDirection_01",
    "OH_TargetPoseDirection_02", "OH_HipsDirection_01", "OH_HipsDirection_02", "OH_TorsoDirection_01",
    "OH_TorsoDirection_02", "OH_FocusDirection_01", "OH_FocusDirection_02", "OH_LookTargetOrigin",
    "OH_LookTargetReference", "OH_LookTarget", "OH_PrimaryAimDirection_01", "OH_PrimaryAimDirection_02",
    "OH_SecondaryAimDirection_01", "OH_SecondaryAimDirection_02", "OH_PromptAlign", "Capsule_Offset",
    "Camera_Attach_Helper", "GM_BRA_L_Breast01_C", "GM_BRA_L_Breast02_C", "GM_BRA_L_Breast02_I",
    "GM_BRA_L_Breast02_O", "GM_BRA_L_Breast03_C", "GM_BRA_L_Breast03_I", "GM_BRA_L_Breast03_O",
    "GM_BRA_L_Breast04_C", "GM_BRA_L_Breast04_I", "GM_BRA_L_Strap01_C", "GM_BRA_R_Breast01_C",
    "GM_BRA_R_Breast02_C", "GM_BRA_R_Breast02_I", "GM_BRA_R_Breast02_O", "GM_BRA_R_Breast03_C",
    "GM_BRA_R_Breast03_I", "GM_BRA_R_Breast03_O", "GM_BRA_R_Breast04_C", "GM_BRA_R_Breast04_I",
    "GM_BRA_R_Strap01_C", "GM_L01_C_Pelvis_CB", "GM_L01_C_Pelvis_CF", "GM_L01_C_Pelvis_CM", "GM_L01_C_Pelvis_L",
    "GM_L01_C_Pelvis_LB", "GM_L01_C_Pelvis_LF", "GM_L01_C_Pelvis_R", "GM_L01_C_Pelvis_RB", "GM_L01_C_Pelvis_RF",
    "GM_L01_C_Spine0_CB", "GM_L01_C_Spine0_CF", "GM_L01_C_Spine0_L", "GM_L01_C_Spine0_LB", "GM_L01_C_Spine0_LF",
    "GM_L01_C_Spine0_R", "GM_L01_C_Spine0_RB", "GM_L01_C_Spine0_RF", "GM_L01_C_Spine1_CB", "GM_L01_C_Spine1_CF",
    "GM_L01_C_Spine1_L", "GM_L01_C_Spine1_LB", "GM_L01_C_Spine1_LF", "GM_L01_C_Spine1_R", "GM_L01_C_Spine1_RB",
    "GM_L01_C_Spine1_RF", "GM_L01_L_Calf01_CB", "GM_L01_L_Calf01_CF", "GM_L01_L_Calf01_I", "GM_L01_L_Calf01_O",
    "GM_L01_L_Calf02_CB", "GM_L01_L_Calf02_CF", "GM_L01_L_Calf02_I", "GM_L01_L_Calf02_O", "GM_L01_L_Knee_CB",
    "GM_L01_L_Knee_CF", "GM_L01_L_Knee_I", "GM_L01_L_Knee_O", "GM_L01_L_Thigh01_CB", "GM_L01_L_Thigh01_CF",
    "GM_L01_L_Thigh01_I", "GM_L01_L_Thigh01_O", "GM_L01_L_Thigh02_CB", "GM_L01_L_Thigh02_CF",
    "GM_L01_L_Thigh02_I", "GM_L01_L_Thigh02_O", "GM_L01_L_ThighButt_CB", "GM_L01_R_Calf01_CB",
    "GM_L01_R_Calf01_CF", "GM_L01_R_Calf01_I", "GM_L01_R_Calf01_O", "GM_L01_R_Calf02_CB", "GM_L01_R_Calf02_CF",
    "GM_L01_R_Calf02_I", "GM_L01_R_Calf02_O", "GM_L01_R_Knee_CB", "GM_L01_R_Knee_CF", "GM_L01_R_Knee_I",
    "GM_L01_R_Knee_O", "GM_L01_R_Thigh01_CB", "GM_L01_R_Thigh01_CF", "GM_L01_R_Thigh01_I", "GM_L01_R_Thigh01_O",
    "GM_L01_R_Thigh02_CB", "GM_L01_R_Thigh02_CF", "GM_L01_R_Thigh02_I", "GM_L01_R_Thigh02_O",
    "GM_L01_R_ThighButt_CB", "GM_U01_C_Pelvis_CB", "GM_U01_C_Pelvis_CF", "GM_U01_C_Pelvis_L",
    "GM_U01_C_Pelvis_LB", "GM_U01_C_Pelvis_LF", "GM_U01_C_Pelvis_R", "GM_U01_C_Pelvis_RB", "GM_U01_C_Pelvis_RF",
    "GM_U01_C_Spine0_CB", "GM_U01_C_Spine0_CF", "GM_U01_C_Spine0_L", "GM_U01_C_Spine0_LB", "GM_U01_C_Spine0_LF",
    "GM_U01_C_Spine0_R", "GM_U01_C_Spine0_RB", "GM_U01_C_Spine0_RF", "GM_U01_C_Spine1_CB", "GM_U01_C_Spine1_CF",
    "GM_U01_C_Spine1_L", "GM_U01_C_Spine1_LB", "GM_U01_C_Spine1_LF", "GM_U01_C_Spine1_R", "GM_U01_C_Spine1_RB",
    "GM_U01_C_Spine1_RF", "GM_U01_C_Spine3_CB", "GM_U01_C_Spine3_CF", "GM_U01_C_Spine3_L", "GM_U01_C_Spine3_LB",
    "GM_U01_C_Spine3_LF", "GM_U01_C_Spine3_R", "GM_U01_C_Spine3_RB", "GM_U01_C_Spine3_RF", "GM_U01_C_Spine4_CB",
    "GM_U01_C_Spine4_CF", "GM_U01_C_Spine4_LB", "GM_U01_C_Spine4_LF", "GM_U01_C_Spine4_RB",
    "GM_U01_C_Spine4_RF", "GM_U01_C_Spine5_CB", "GM_U01_C_Spine5_CF", "GM_U01_C_Spine5_LB",
    "GM_U01_C_Spine5_LF", "GM_U01_C_Spine5_RB", "GM_U01_C_Spine5_RF", "GM_U01_C_Trap", "GM_U01_L_Delt_B",
    "GM_U01_L_Delt_F", "GM_U01_L_Delt_O", "GM_U01_L_Thigh01_CB", "GM_U01_L_Thigh01_CF", "GM_U01_L_Thigh01_O",
    "GM_U01_L_Trap", "GM_U01_R_Delt_B", "GM_U01_R_Delt_F", "GM_U01_R_Delt_O", "GM_U01_R_Thigh01_CB",
    "GM_U01_R_Thigh01_CF", "GM_U01_R_Thigh01_O", "GM_U01_R_Trap", "GM_U02_C_Pelvis_CB", "GM_U02_C_Pelvis_L",
    "GM_U02_C_Pelvis_LB", "GM_U02_C_Pelvis_LF", "GM_U02_C_Pelvis_R", "GM_U02_C_Pelvis_RB", "GM_U02_C_Pelvis_RF",
    "GM_U02_C_Spine0_CB", "GM_U02_C_Spine0_CF", "GM_U02_C_Spine0_L", "GM_U02_C_Spine0_LB", "GM_U02_C_Spine0_LF",
    "GM_U02_C_Spine0_R", "GM_U02_C_Spine0_RB", "GM_U02_C_Spine0_RF", "GM_U02_L_Thigh01_CB",
    "GM_U02_L_Thigh01_CF", "GM_U02_L_Thigh01_O", "GM_U02_R_Thigh01_CB", "GM_U02_R_Thigh01_CF",
    "GM_U02_R_Thigh01_O",
    // Her hands, for hand contact (physics overhaul).
    "SKEL_L_Forearm", "SKEL_L_Hand", "SKEL_L_Finger00", "SKEL_L_Finger01", "SKEL_L_Finger02", "SKEL_L_Finger10",
    "SKEL_L_Finger11", "SKEL_L_Finger12", "SKEL_L_Finger13", "SKEL_L_Finger20", "SKEL_L_Finger21", "SKEL_L_Finger22",
    "SKEL_L_Finger23", "SKEL_L_Finger30", "SKEL_L_Finger31", "SKEL_L_Finger32", "SKEL_L_Finger33", "SKEL_L_Finger40",
    "SKEL_L_Finger41", "SKEL_L_Finger42", "SKEL_L_Finger43", "SKEL_R_Forearm", "SKEL_R_Hand", "SKEL_R_Finger00",
    "SKEL_R_Finger01", "SKEL_R_Finger02", "SKEL_R_Finger10", "SKEL_R_Finger11", "SKEL_R_Finger12", "SKEL_R_Finger13",
    "SKEL_R_Finger20", "SKEL_R_Finger21", "SKEL_R_Finger22", "SKEL_R_Finger23", "SKEL_R_Finger30", "SKEL_R_Finger31",
    "SKEL_R_Finger32", "SKEL_R_Finger33", "SKEL_R_Finger40", "SKEL_R_Finger41", "SKEL_R_Finger42", "SKEL_R_Finger43",
];

/// Clothing bones whose name is not known.
const TAGS: [u32; 81] = [
    0x0107_C824, 0x035A_FF89, 0x0808_83DC, 0x094C_8629, 0x0A15_1EE3, 0x0D8E_B16E, 0x0F5A_DE0D, 0x14FA_A668,
    0x1CE3_44BE, 0x1FAF_D944, 0x202C_DA52, 0x22C0_A06A, 0x230E_2814, 0x2365_024E, 0x2956_A8A1, 0x29EA_D6B8,
    0x2E21_E33C, 0x30DD_E8F0, 0x3749_F544, 0x3E30_22C9, 0x3FD5_A764, 0x42F2_4F32, 0x4586_9608, 0x46A1_4A03,
    0x4A04_107A, 0x4F72_DF53, 0x5003_7606, 0x5073_E03E, 0x50C1_9EFD, 0x5125_EB99, 0x53F7_5B3B, 0x5B64_F632,
    0x5BD8_92C8, 0x5D06_2B5F, 0x62FB_D3B3, 0x6855_916A, 0x6867_B4A4, 0x6EE9_0906, 0x6F5E_9BB8, 0x7456_C39D,
    0x747B_10B6, 0x7622_4A42, 0x7746_378E, 0x7A40_E810, 0x7C2A_5AC5, 0x7D16_C44C, 0x7D61_FDA9, 0x7D76_88A4,
    0x7F83_3F27, 0x802F_E103, 0x8073_C0AE, 0x82F6_31E0, 0x8500_67FE, 0x861E_9A21, 0x8B51_7A56, 0x8FD6_65BF,
    0x9711_38D9, 0x9C5D_81BC, 0xA223_8860, 0xA2D6_20C2, 0xA634_E6A0, 0xAD85_BBAE, 0xB312_26D6, 0xB38B_D86D,
    0xB42A_AA6F, 0xBCF6_1422, 0xC11A_C63A, 0xCD29_A185, 0xD2BF_3C04, 0xD34A_5287, 0xD466_72DE, 0xD7CA_BDCC,
    0xDECD_640D, 0xEA91_1213, 0xEB83_B360, 0xEC08_BA02, 0xEF6B_C2AE, 0xF3B0_FE98, 0xFB5E_AC5F, 0xFB60_38D9,
    0xFD25_77C6,
];

/// The names of all bones that carry the body and the clothes, with their numbers in this skeleton. Script thread only.
pub(crate) fn bones(skel: usize) -> Vec<(u32, i32)> {
    let tags = NAMES.iter().map(|n| joaat32(n)).chain(TAGS);
    tags.filter_map(|tag| Some((tag, bone_index_from_tag(skel, tag).filter(|b| *b >= 0)?))).collect()
}

/// `{name: {parent, local: [turn x y z w, place, size], object: [the same in the skeleton's own space]}}`.
/// Script thread only. The pose is the one that was drawn last, with everything this mod puts on top.
pub fn dump(skel: usize) -> Option<serde_json::Value> {
    dump_with(skel, |tag| bone_index_from_tag(skel, tag))
}

fn dump_with(skel: usize, index_of: impl Fn(u32) -> Option<i32>) -> Option<serde_json::Value> {
    let layout = unsafe { Layout::read(skel) }?;
    let pose = unsafe { Pose::read(skel) }?;
    let known = NAMES.iter().map(|n| ((*n).to_owned(), joaat32(n))).chain(TAGS.iter().map(|t| (format!("0x{t:08X}"), *t)));
    let mut out = BTreeMap::new();
    for (name, tag) in known {
        let Some(bone) = index_of(tag).filter(|&b| b >= 0 && b < layout.total) else { continue };
        let Some(slot) = (unsafe { pose.slot(bone) }) else { continue };
        let (Some(local), Some(object)) = (unsafe { pose.values(pose.buf, slot) }, unsafe { pose.values(pose.obj, slot) }) else {
            continue;
        };
        out.insert(
            name,
            serde_json::json!({ "bone": bone, "parent": unsafe { layout.parent(bone) }, "local": round(local), "object": round(object) }),
        );
    }
    serde_json::to_value(out).ok()
}

/// Six decimals are 0.001 mm. A value that is no number would make the whole file unreadable.
fn round(v: [f32; 10]) -> [f64; 10] {
    v.map(|x| if x.is_finite() { (f64::from(x) * 1e6).round() / 1e6 } else { 0.0 })
}
