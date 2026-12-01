package com.mversion.sticky

import android.app.Application
import android.content.Context
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch
import java.util.concurrent.TimeUnit

class StickyApp : Application() {
    override fun onCreate() {
        super.onCreate()
        ready(this)
        Reminders.channel(this)
        SyncWorker.periodic(this)
        // after every change: alarms follow, and a change made here goes up soon
        CoroutineScope(SupervisorJob() + Dispatchers.Default).launch {
            Store.version.drop(1).collect {
                Reminders.schedule(this@StickyApp)
                if (System.currentTimeMillis() - Store.changedHere < 5000) SyncWorker.soon(this@StickyApp)
            }
        }
    }

    companion object {
        fun ready(context: Context) {
            Store.init(context.applicationContext)
            Account.init(context.applicationContext)
        }
    }
}

/** Syncs in the background: every 15 minutes, and soon after a change here. */
class SyncWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    override suspend fun doWork(): Result {
        StickyApp.ready(applicationContext)
        if (!Account.signedIn) return Result.success()
        return if (Sync.once(applicationContext).isSuccess) Result.success() else Result.retry()
    }

    companion object {
        private val online = Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build()

        fun periodic(context: Context) {
            val req = PeriodicWorkRequestBuilder<SyncWorker>(15, TimeUnit.MINUTES).setConstraints(online).build()
            WorkManager.getInstance(context).enqueueUniquePeriodicWork("sync", ExistingPeriodicWorkPolicy.KEEP, req)
        }

        fun soon(context: Context) {
            val req = OneTimeWorkRequestBuilder<SyncWorker>().setConstraints(online).setInitialDelay(1, TimeUnit.SECONDS).build()
            WorkManager.getInstance(context).enqueueUniqueWork("sync-now", ExistingWorkPolicy.REPLACE, req)
        }
    }
}
