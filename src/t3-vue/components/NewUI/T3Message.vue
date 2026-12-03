<template>
  <div>
    <a-alert :message="commonMsg" type="error" show-icon closable @close="onClose" v-if="globalMsgShow" />
  </div>
</template>

<script setup lang="ts">
import { computed, ref, onMounted } from 'vue';
import { Alert as AAlert } from 'ant-design-vue';
import { globalMsgShow } from '@legacy-hvac/Data/Constant/RefConstant';
import { globalMsg } from '@legacy-hvac/Data/T3Data';
import { commonMsg } from '@legacy-hvac/Data/Constant/RefConstant';
import AntdUtil from '@legacy-hvac/Opt/UI/AntdUtil';

const onClose = (e: MouseEvent) => {
  AntdUtil.CloseGlobalMsg();
};

</script>
