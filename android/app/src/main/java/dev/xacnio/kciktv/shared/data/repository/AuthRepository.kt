package dev.xacnio.kciktv.shared.data.repository

import android.util.Log
import dev.xacnio.kciktv.shared.data.api.LoginRequest
import dev.xacnio.kciktv.shared.data.api.MobileLoginRequest
import dev.xacnio.kciktv.shared.data.api.RetrofitClient
import dev.xacnio.kciktv.shared.data.api.UserResponse
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import dev.xacnio.kciktv.shared.data.repository.AuthRepository

sealed class LoginResult {
    data class Success(val token: String, val user: UserResponse?) : LoginResult()
    data class TwoFARequired(val message: String) : LoginResult()
    data class Error(val message: String) : LoginResult()
}

class AuthRepository {
    
    private val authService = RetrofitClient.authService
    private val channelService = RetrofitClient.channelService
    
    companion object {
        private const val TAG = "AuthRepository"
    }
    
    /** [email] may also be a username; [otp] is the 2FA code. */
    suspend fun login(email: String, password: String, otp: String? = null): LoginResult = withContext(Dispatchers.IO) {
        try {
            val request = MobileLoginRequest(
                email = email,
                password = password,
                oneTimePassword = otp
            )
            
            Log.d(TAG, "Attempting login for: $email")
            val response = authService.mobileLogin(request = request)
            
            if (response.isSuccessful) {
                val token = response.body()?.string()?.filter { it.code in 33..126 } // Only printable non-space ASCII
                if (!token.isNullOrEmpty()) {
                    Log.d(TAG, "Login successful, token received (${token.length} chars)")
                    
                    // Token is "userid|token" and is used as-is.
                    var userResponse = try {
                        val authHeader = "Bearer $token"
                        val userResult = authService.getUser(authHeader)
                        if (userResult.isSuccessful) userResult.body() else null
                    } catch (e: Exception) {
                        Log.e(TAG, "Failed to get user info: ${e.message}")
                        null
                    }

                    // The user endpoint may lack the profile picture; the channel API has it.
                    val username = userResponse?.username ?: email
                    if (userResponse?.profilePic.isNullOrEmpty()) {
                        try {
                            val channelResult = channelService.getChannel(username)
                            if (channelResult.isSuccessful) {
                                val channelPic = channelResult.body()?.user?.profilePic
                                if (!channelPic.isNullOrEmpty()) {
                                    Log.d(TAG, "Fetched profile pic from channel API: $channelPic")
                                    userResponse = userResponse?.copy(profilePic = channelPic) ?: UserResponse(
                                        id = null,
                                        username = username,
                                        email = email,
                                        bio = null,
                                        profilePic = channelPic,
                                        streamerChannel = null
                                    )
                                }
                            }
                        } catch (e: Exception) {
                            Log.e(TAG, "Channel API fallback failed: ${e.message}")
                        }
                    }
                    
                    return@withContext LoginResult.Success(token, userResponse)
                } else {
                    return@withContext LoginResult.Error("Could not get token (empty response)")
                }
            } else {
                val errorBody = response.errorBody()?.string() ?: ""
                Log.e(TAG, "Login failed: ${response.code()}, $errorBody")
                
                if (response.code() == 401) {
                    if (errorBody.contains("2fa", ignoreCase = true) || errorBody.contains("one_time_password", ignoreCase = true)) {
                        return@withContext LoginResult.TwoFARequired("OTP verification required")
                    } else {
                        return@withContext LoginResult.Error("Invalid username or password")
                    }
                }
                
                if (response.code() == 422) {
                    return@withContext LoginResult.Error("Invalid data input")
                }
                
                return@withContext LoginResult.Error("Login failed: ${response.code()}")
            }
        } catch (e: Exception) {
            Log.e(TAG, "Login exception: ${e.message}", e)
            return@withContext LoginResult.Error("Connection error: ${e.message}")
        }
    }

    suspend fun fetchUserInfo(token: String): UserResponse? = withContext(Dispatchers.IO) {
        try {
            val response = authService.getUser(token)
            if (response.isSuccessful) response.body() else null
        } catch (e: Exception) {
            Log.e("AuthRepository", "fetchUserInfo failed: ${e.message}")
            null
        }
    }
    suspend fun fetchKicksBalance(token: String): dev.xacnio.kciktv.shared.data.api.KicksBalanceData? = withContext(Dispatchers.IO) {
        try {
            val response = authService.getKicksBalance("Bearer $token")
            if (response.isSuccessful) response.body()?.data else null
        } catch (e: Exception) {
            Log.e(TAG, "fetchKicksBalance failed: ${e.message}")
            null
        }
    }
    suspend fun sendGift(
        token: String,
        channelId: Long,
        giftId: String,
        message: String
    ): dev.xacnio.kciktv.shared.data.api.SendGiftResponse? = withContext(Dispatchers.IO) {
        try {
            val idempotencyKey = java.util.UUID.randomUUID().toString()
            val request = dev.xacnio.kciktv.shared.data.api.SendGiftRequest(giftId, message, idempotencyKey)
            val response = authService.sendGift("Bearer $token", channelId, request)
            
            if (response.isSuccessful) {
                response.body()
            } else {
                val errorStr = response.errorBody()?.string()
                if (!errorStr.isNullOrEmpty()) {
                    try {
                        val json = org.json.JSONObject(errorStr)
                        val dataObj = json.optJSONObject("data")
                        val details = dataObj?.optString("details")
                        
                        dev.xacnio.kciktv.shared.data.api.SendGiftResponse(
                            data = dev.xacnio.kciktv.shared.data.api.SendGiftData(null, null, details, null),
                            message = json.optString("message", "Error")
                        )
                    } catch (e: Exception) {
                        dev.xacnio.kciktv.shared.data.api.SendGiftResponse(null, "Error: ${response.code()}")
                    }
                } else {
                    null
                }
            }
        } catch (e: Exception) {
            Log.e(TAG, "sendGift failed: ${e.message}")
            null
        }
    }
}

